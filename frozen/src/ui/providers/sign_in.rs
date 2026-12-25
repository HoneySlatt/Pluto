//! Signs a provider in from its settings (`ProviderAuthenticationSection.tsx`).
//!
//! The steps are the server's: `provider.auth.subscribe` tells them, only while the section is
//! drawn, and every other request answers only that it was taken or not. What the user types, a
//! key, a code or the address a browser landed on, is sent once and forgotten as it leaves; it
//! never goes to the drafts, the settings, the toasts or the logs.
//!
//! A sign-in in a `terminal` ends with the page, even when that is left before the terminal shows;
//! the others go on without it.
use std::collections::BTreeMap;

use eframe::egui::text::LayoutJob;
use eframe::egui::{self, Color32, CornerRadius, Key, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::provider_setup::{LAST_CHATGPT_ACCOUNT, OTHER_CHATGPT_ACCOUNT, site};
use pluto_core::undrawn::named;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::InstanceRow;
use super::add_instance::{Kind, dialog_button_enabled};
use super::setup::keeps_accounts;
use crate::app::App;
use crate::protocol::{Action, UNKNOWN_REQUEST, UNNAMED_ERROR};
use crate::theme::{self, Weight, font};
use crate::timeline::notices::web_url;
use crate::ui::secret_field::forget_undo;
use crate::ui::settings::{
    Control, Flow, Row, RowAction, Split, TEXT_MAX, row_divider, row_height, split,
};
use crate::ui::thread_menu::Confirm;
use crate::ui::widgets;

pub(super) mod accounts;
mod terminal;

const KEY: &str = "provider-auth:";
/// The command of a confirmed sign-out, for `App::provider_act_confirmed`.
pub(super) const SIGN_OUT_COMMAND: &str = "pluto.provider.sign-out";
/// The longest value the server takes (`ProviderAuthCompleteInput`, `ProviderAuthResponse`).
const TYPED_MAX: usize = 16_384;
pub(super) const FAILED: &str = "Provider sign-in failed. Try again.";
const GONE: &str = "What was chosen to sign in with is no longer offered. Choose again.";

pub(super) const PAD: Vec2 = Vec2::new(16.0, 12.0);
pub(super) const BUTTON: f32 = 28.0;
pub(super) const GAP: f32 = 6.0;

/// The sign-in of the instance on screen.
#[derive(Default)]
pub(crate) struct ProviderSignIn {
    followed: Option<Followed>,
    /// Numbers the subscriptions and the requests, so that a late answer matches nothing.
    asked: u64,
    /// The section was drawn since the last `settle_provider_sign_in`.
    drawn: bool,
    /// The instances whose sign-in in a terminal was left before the server told its flow, by the
    /// key of the request that began it: it is cancelled then.
    left: BTreeMap<String, String>,
    /// The pages a test would have opened.
    #[cfg(test)]
    opened: Vec<String>,
}

struct Followed {
    instance: String,
    /// The subscription.
    key: String,
    /// `standing` of the provider when the subscription was opened.
    standing: Value,
    /// `ProviderAuthState`, null until the server gives it.
    state: Value,
    /// Why no more state comes.
    lost: Option<Lost>,
    /// The one request on its way.
    pending: Option<Pending>,
    failure: Option<String>,
    /// The sign-in method chosen, empty for the provider's own choice.
    method: String,
    /// The accounts of a Codex that the server keeps.
    picker: accounts::Picker,
    /// The user could not end a page that answers to the server's own machine.
    by_code: bool,
    typed: Typed,
    /// The program of the step, when it is one in a terminal.
    program: Option<terminal::Program>,
    /// The server does not look at the provider again by itself once this sign-in is over.
    reads_again: bool,
}

pub(super) enum Lost {
    /// The server is older than what was asked: what it is for is not shown.
    Unknown,
    /// Its words, or the client's.
    Because(String),
}

struct Pending {
    key: String,
    /// The flow it is about, none for one that begins or ends the whole sign-in.
    flow: Option<String>,
    then: Then,
}

/// What follows a request that the server took.
enum Then {
    Nothing,
    /// The sign-in goes on: the answer tells its flow, as the subscription does.
    Begun,
    /// The account chosen in the list was removed from it.
    Removed,
    /// The page opens: the server has the user's consent.
    Open(String),
    /// The sign-in begins again: the server has stopped the last one, before which it takes no
    /// other.
    StartAgain,
}

/// What the user types for one step of one flow.
#[derive(Default)]
struct Typed {
    step: String,
    values: BTreeMap<String, Zeroizing<String>>,
}

impl Typed {
    /// Leaves the values of another step behind.
    fn at(&mut self, step: String, ctx: &egui::Context) -> &mut Self {
        if self.step != step {
            self.forget(ctx);
            self.step = step;
        }
        self
    }

    /// Drops the values, and what egui keeps of the fields to undo.
    fn forget(&mut self, ctx: &egui::Context) {
        for name in std::mem::take(&mut self.values).into_keys() {
            forget_undo(ctx, field_id(&self.step, &name));
        }
    }
}

fn field_id(step: &str, name: &str) -> egui::Id {
    egui::Id::new(("provider-sign-in-field", step, name))
}

/// What the server waits for (`ProviderAuthInteraction`), as far as this client can give it.
enum Ask<'a> {
    /// Nothing, or no more than `authorizationUrl`.
    Nothing,
    Browser {
        consent: bool,
        callback: bool,
        /// The page ends on an address of the server's own machine, which it catches itself.
        /// Where the provider says nothing of it, the page ends anywhere.
        caught: bool,
        code: bool,
    },
    DeviceCode(&'a str),
    Credentials(Vec<Field<'a>>),
    Terminal,
    /// A kind this client does not know, or one without what it needs.
    Unknown(&'a str),
}

struct Field<'a> {
    name: &'a str,
    label: &'a str,
    secret: bool,
}

impl<'a> Ask<'a> {
    fn of(state: &'a Value) -> Self {
        let interaction = &state["interaction"];
        if interaction.is_null() {
            return Self::Nothing;
        }
        let kind = interaction["type"].as_str().unwrap_or_default();
        let text = |key: &str| interaction[key].as_str();
        let known = match kind {
            _ if text("id").is_none() => None,
            "browser" => text("url").map(|_| Self::Browser {
                consent: interaction["requiresConsent"] == true,
                callback: interaction["acceptsCallback"] == true,
                caught: interaction["acceptsCallback"] == false,
                code: interaction["callbackKind"] == "code",
            }),
            "deviceCode" => text("url").and(text("userCode")).map(Self::DeviceCode),
            "credentials" => fields(interaction).map(Self::Credentials),
            "terminal" => Some(Self::Terminal),
            _ => None,
        };
        known.unwrap_or(Self::Unknown(kind))
    }
}

/// The fields of a `credentials` interaction; none unless every one can be asked for.
fn fields(interaction: &Value) -> Option<Vec<Field<'_>>> {
    let fields = interaction["fields"].as_array()?.iter();
    fields
        .map(|field| {
            Some(Field {
                name: field["name"].as_str()?,
                label: field["label"].as_str()?,
                // One that does not say is hidden.
                secret: field["secret"] != false,
            })
        })
        .collect()
}

impl Followed {
    /// A value of the subscription, or its end.
    fn hear(&mut self, result: &Result<Value, String>) {
        let lost = match result {
            // Another instance's: never this one's.
            Ok(state)
                if state["instanceId"]
                    .as_str()
                    .is_some_and(|id| id != self.instance) =>
            {
                return;
            }
            Ok(state) if state["instanceId"].is_string() && state["phase"].is_string() => {
                // What was refused before the sign-in succeeded no longer matters.
                let succeeded = state["phase"] == "succeeded";
                if succeeded || state["flowId"] != self.state["flowId"] {
                    self.failure = None;
                }
                let flow = state["flowId"].as_str();
                // Nor does what the answer to a request about it says, or about an earlier flow.
                self.pending.take_if(|pending| {
                    pending.flow.is_some() && (succeeded || pending.flow.as_deref() != flow)
                });
                self.state = state.clone();
                self.lost = None;
                return;
            }
            Ok(Value::Null) => {
                Lost::Because("The server stopped following this provider's sign-in.".into())
            }
            Ok(_) => Lost::Because("The state of this sign-in could not be read.".into()),
            Err(error) if error == UNKNOWN_REQUEST => Lost::Unknown,
            Err(error) => Lost::Because(error.clone()),
        };
        self.state = Value::Null;
        self.lost = Some(lost);
    }

    fn flow(&self) -> Option<&str> {
        self.state["flowId"].as_str()
    }

    /// Whether a sign-in goes on, this client's or another's.
    fn is_active(&self) -> bool {
        is_active(&self.state)
    }

    /// `draftId`: what is typed for one step serves no other.
    fn step(&self) -> String {
        let interaction = self.state["interaction"]["id"].as_str();
        format!(
            "{}:{}",
            self.flow().unwrap_or_default(),
            interaction.unwrap_or_default()
        )
    }

    /// The page to sign in on, as the server gave it: with a step this client does not know too,
    /// as T3's client does, but not beside a terminal, which the page does not replace.
    fn page(&self) -> Option<&str> {
        match Ask::of(&self.state) {
            Ask::Browser { .. } | Ask::DeviceCode(_) => self.state["interaction"]["url"].as_str(),
            Ask::Terminal => None,
            _ => self.state["authorizationUrl"].as_str(),
        }
    }

    /// `ProviderAuthMethod`s, as (value, label) after the provider's own choice.
    fn methods(&self) -> Vec<(String, String)> {
        let methods = self.state["methods"].as_array().into_iter().flatten();
        let offered = methods.filter_map(|method| {
            let id = method["id"].as_str()?.to_owned();
            Some((id, named(method["name"].as_str()?)))
        });
        let own = (String::new(), "Provider default".to_owned());
        std::iter::once(own).chain(offered).collect()
    }
}

/// A phase of a later server is one that is not known to be over.
fn is_active(state: &Value) -> bool {
    !matches!(
        state["phase"].as_str(),
        None | Some("idle" | "succeeded" | "failed" | "cancelled")
    )
}

/// What the state of a provider's program and account was: a subscription that failed under one
/// may not under another.
fn standing(live: &Value) -> Value {
    json!([
        live["enabled"],
        live["installed"],
        live["status"],
        live["auth"]["status"]
    ])
}

/// What the user did in the section.
#[derive(Clone)]
enum Act {
    /// Asks again for the sign-in's state.
    Follow,
    SignIn,
    /// Leaves a page that this browser cannot end for a sign-in it can.
    UseCode,
    Open(String),
    Copy(String),
    Cancel,
    SignOut,
    /// The address or the code the browser ended on.
    Complete,
    Credentials,
    /// The provider's own pages about its setup.
    Docs(String),
    /// Opens the list of accounts, or closes it.
    Choose(bool),
    /// Signs in by the method of an account, or of another one.
    Connect(String),
    /// Forgets the account of a method, which never connected.
    RemoveAccount(String),
}

struct Button {
    act: Act,
    label: &'static str,
    kind: Kind,
    enabled: bool,
}

/// What the section says and offers.
struct Account {
    title: &'static str,
    text: String,
    /// Shown after `text`, blurred until it is asked for.
    email: Option<String>,
    /// The server's words on a sign-in that failed.
    status: Option<String>,
    /// The page's address, when it is one that a browser may open.
    link: Option<String>,
    buttons: Vec<Button>,
    /// Nothing is on its way, and the server still follows the sign-in.
    ready: bool,
    active: bool,
}

impl Account {
    /// `accountDescription` and the row's buttons, for `live` on the server named `server`.
    fn of(followed: Option<&Followed>, live: &Value, server: &str) -> Self {
        let none = Value::Null;
        let state = followed.map_or(&none, |f| &f.state);
        let phase = state["phase"].as_str();
        let ask = Ask::of(state);
        // It may hold an agent's words, or the last of what its program wrote.
        let message = state["message"].as_str().filter(|m| !m.trim().is_empty());
        let message = message.map(named);
        let message = message.as_deref();
        let auth = &live["auth"];
        let active = is_active(state);
        let signed_in = auth["status"] == "authenticated"
            || (auth["status"] == "unknown" && phase == Some("succeeded"));
        // An agent of the ACP registry may tell of no way to sign in.
        let no_way = live["driver"] == "acpRegistry"
            && !active
            && !signed_in
            && state["methods"].as_array().is_some_and(Vec::is_empty);
        let docs = live["setup"]["documentationUrl"].as_str();
        let docs = docs.filter(|_| no_way).and_then(web_url);
        let connects = live["driver"] == "antigravity"
            && matches!(
                auth["type"].as_str(),
                Some("gemini-api-key" | "agent-platform")
            );
        let or = |connect: &'static str, sign_in: &'static str| {
            if connects { connect } else { sign_in }
        };
        let mine = followed.and_then(Followed::flow).is_some();
        let page = followed.and_then(Followed::page);
        let email = auth["email"].as_str().map(str::trim);
        let email = email.filter(|email| signed_in && !active && !email.is_empty());
        let text = match (phase, &ask) {
            // Begun from another client, which alone can go on with it.
            (Some(_), _) if active && !mine && message.is_some() => {
                message.unwrap_or_default().to_owned()
            }
            (Some("starting"), _) => message
                .unwrap_or(or("Connecting\u{2026}", "Starting sign-in\u{2026}"))
                .to_owned(),
            (Some("verifying"), _) => or(
                "Checking credentials and loading models\u{2026}",
                "Checking your account\u{2026}",
            )
            .to_owned(),
            (Some("waiting"), Ask::Terminal) => {
                "Complete sign-in in the terminal below.".to_owned()
            }
            (Some("waiting"), Ask::Unknown(kind)) if page.is_none() => {
                elsewhere(&format!("a step this client does not know{}", quoted(kind)))
            }
            (Some("waiting"), Ask::Credentials(_)) => "Enter your credentials below.".to_owned(),
            (Some("waiting"), _) => "Finish signing in in your browser.".to_owned(),
            (Some(phase), _) if active => format!(
                "This sign-in is in a state this client does not know{}.",
                quoted(phase)
            ),
            _ if email.is_some() => "Signed in as".to_owned(),
            _ if signed_in => "Signed in.".to_owned(),
            _ if no_way => {
                let site = docs.as_deref().and_then(site);
                let at = site.map(|site| format!(" They are at {site}."));
                format!(
                    "No in-app sign-in advertised. Follow the provider's docs to finish setup.{}",
                    at.unwrap_or_default()
                )
            }
            _ if connects => format!("Connect on {server} to load models."),
            _ => format!("Sign in on {server}."),
        };

        let ready = followed.is_some_and(|f| f.pending.is_none() && f.lost.is_none());
        let known = ready && phase.is_some();
        let lost = followed.is_some_and(|f| f.lost.is_some());
        let by_code = followed.is_some_and(|f| f.by_code);
        let mut buttons = Vec::new();
        let mut button = |act, label, kind, enabled| {
            buttons.push(Button {
                act,
                label,
                kind,
                enabled,
            });
        };
        if let Some(page) = page {
            let open = Act::Open(page.to_owned());
            button(open, "Open browser", Kind::Outline, ready);
        }
        if active && mine {
            if matches!(ask, Ask::Browser { caught: true, .. }) && !by_code {
                button(Act::UseCode, "Use a code instead", Kind::GhostMuted, ready);
            }
            button(Act::Cancel, "Cancel", Kind::GhostMuted, ready);
        } else if !active {
            if lost {
                button(Act::Follow, "Try again", Kind::Outline, true);
            }
            let label = match phase {
                _ if signed_in => "Change account",
                Some("failed" | "cancelled") => or("Retry connection", "Retry sign-in"),
                _ => or("Connect", "Sign in"),
            };
            let runs = live["enabled"] != false && live["installed"] != false;
            if let Some(docs) = docs {
                button(Act::Docs(docs), "Open docs", Kind::Outline, true);
            } else if !no_way {
                button(Act::SignIn, label, Kind::Outline, known && runs);
            }
            if signed_in && auth["canLogout"] != false {
                button(Act::SignOut, "Sign out", Kind::GhostMuted, known);
            }
        }
        Self {
            title: "Account",
            text,
            email: email.map(str::to_owned),
            status: message
                .filter(|_| phase == Some("failed"))
                .map(str::to_owned),
            link: page.and_then(web_url),
            buttons,
            ready,
            active,
        }
    }
}

/// The server lets only the client that began a sign-in go on with it: it is begun again there.
fn elsewhere(needs: &str) -> String {
    format!(
        "This sign-in needs {needs}: it must be finished in T3's web client. Cancel it here, then \
         sign in from there."
    )
}

fn quoted(kind: &str) -> String {
    if kind.is_empty() {
        String::new()
    } else {
        format!(" (`{kind}`)")
    }
}

impl App {
    /// Follows the sign-in of `instance` while its section is drawn; false when the server has
    /// none to show.
    pub(super) fn follow_provider_sign_in(
        &mut self,
        ctx: &egui::Context,
        instance: &str,
        live: &Value,
    ) -> bool {
        self.provider_sign_in.drawn = true;
        let followed = self.provider_sign_in.followed.as_ref();
        let current = followed.is_some_and(|f| {
            f.instance == instance && (f.lost.is_none() || f.standing == standing(live))
        });
        if !current && self.connected() {
            self.subscribe_to_sign_in(ctx, instance, live);
        }
        let followed = self.provider_sign_in.followed.as_ref();
        !followed.is_some_and(|f| matches!(f.lost, Some(Lost::Unknown)))
    }

    /// Asks for the state of the sign-in of `instance`, in place of what was followed.
    fn subscribe_to_sign_in(&mut self, ctx: &egui::Context, instance: &str, live: &Value) {
        // What was chosen still is: the server ends a subscription when it looks at the agent again,
        // as after a sign-in that failed.
        let followed = self.provider_sign_in.followed.as_ref();
        let same = followed.filter(|followed| followed.instance == instance);
        let method = same.map_or_else(String::new, |followed| followed.method.clone());
        self.leave_provider_sign_in(ctx);
        let key = self.provider_sign_in.next_key();
        self.provider_sign_in.followed = Some(Followed {
            instance: instance.to_owned(),
            key: key.clone(),
            standing: standing(live),
            state: Value::Null,
            lost: None,
            pending: None,
            failure: None,
            method,
            picker: accounts::Picker::default(),
            by_code: false,
            typed: Typed::default(),
            program: None,
            reads_again: false,
        });
        self.send(Action::Stream {
            key,
            method: "provider.auth.subscribe",
            payload: json!({"instanceId": instance}),
        });
    }

    /// Stops following once the section is no longer drawn, or the connection dropped: after the
    /// rest of the frame.
    pub(crate) fn settle_provider_sign_in(&mut self, ctx: &egui::Context) {
        let drawn = std::mem::take(&mut self.provider_sign_in.drawn);
        if !(drawn && self.connected()) {
            self.leave_provider_sign_in(ctx);
        }
    }

    /// The connection dropped, or is left: the server gives no flow to cancel any more.
    pub(super) fn sign_ins_lost(&mut self) {
        self.provider_sign_in.left.clear();
    }

    pub(super) fn leave_provider_sign_in(&mut self, ctx: &egui::Context) {
        if let Some(mut followed) = self.provider_sign_in.followed.take() {
            followed.typed.forget(ctx);
            self.leave_terminal(&mut followed);
            let undecided = followed.reads_again && followed.is_active();
            self.send(Action::StopStream(followed.key));
            if undecided {
                self.read_provider_again(&followed.instance);
            }
        }
    }

    /// What the subscription and the requests bring. A late answer, of a page left or of a flow
    /// that is over, matches neither.
    pub(crate) fn provider_sign_in_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if !key.starts_with(KEY) {
            return false;
        }
        if self.program_answered(key, result.is_ok()) || self.left_sign_in_answered(key, result) {
            return true;
        }
        let Some(followed) = self.provider_sign_in.followed.as_mut() else {
            return true;
        };
        if followed.key == key {
            let (first, active) = (followed.state.is_null(), followed.is_active());
            followed.hear(result);
            let ended = followed.hear_terminal(first);
            let over = active && !followed.state.is_null() && !followed.is_active();
            let changed = (over && std::mem::take(&mut followed.reads_again))
                .then(|| followed.instance.clone());
            let connected = over || first;
            if let Some(terminal) = ended {
                self.return_terminal(&terminal);
            }
            if let Some(instance) = changed {
                self.read_provider_again(&instance);
            }
            if connected {
                self.account_connected(first);
            }
        } else if let Some(pending) = followed.pending.take_if(|pending| pending.key == key) {
            match (result, pending.then) {
                (Ok(_), Then::Nothing | Then::Begun) => {}
                (Ok(_), Then::Removed) => followed.picker.forget_choice(),
                (Ok(_), Then::Open(page)) => self.open_sign_in_page(&page),
                (Ok(_), Then::StartAgain) => self.start_provider_sign_in(),
                (Err(error), then) => {
                    if matches!(then, Then::StartAgain) {
                        followed.by_code = false;
                    }
                    let unnamed = error == UNNAMED_ERROR;
                    followed.failure = Some(if unnamed { FAILED } else { error }.to_owned());
                }
            }
        }
        true
    }

    /// Has the server look at a provider again, whose sign-in is over or was left: it tells what it
    /// finds as it does any change of a provider.
    pub(super) fn read_provider_again(&mut self, instance: &str) {
        let key = self.provider_sign_in.next_key();
        let payload = json!({"instanceId": instance});
        self.send_request(key, "server.refreshProviders", payload);
    }

    /// Begins the followed sign-in, by the method chosen.
    fn start_provider_sign_in(&mut self) {
        let caught = self.server_catches_callback();
        let Some(followed) = self.provider_sign_in.followed.as_mut() else {
            return;
        };
        let mode = if caught && !followed.by_code {
            "server"
        } else {
            "client"
        };
        let mut payload = json!({"callbackMode": mode});
        let chosen = &followed.method;
        // These are the server's own, which it takes whether it lists them or not.
        let own = [LAST_CHATGPT_ACCOUNT, OTHER_CHATGPT_ACCOUNT].contains(&chosen.as_str());
        if !(own || followed.methods().iter().any(|(id, _)| id == chosen)) {
            // Without it, the server would sign in with another account than the one chosen.
            followed.method.clear();
            self.choose_account(true);
            if let Some(followed) = self.provider_sign_in.followed.as_mut() {
                followed.failure = Some(GONE.into());
            }
            return;
        }
        if !chosen.is_empty() {
            payload["methodId"] = json!(chosen);
        }
        let instance = followed.instance.clone();
        // It is wanted again: the server gives the one that was begun, if it has not ended.
        let left = &mut self.provider_sign_in.left;
        left.retain(|_, of| *of != instance);
        self.ask_provider_sign_in("provider.auth.start", None, payload, Then::Begun);
    }

    /// Whether the server is on this machine, where it catches the browser's answer itself. A
    /// loopback address does not say it: an SSH tunnel ends on one too, and carries the server's
    /// port alone. The machine's name does, for a server that tells its own; two machines of one
    /// name are taken for one, which `Act::UseCode` leaves a way out of.
    pub(crate) fn server_catches_callback(&self) -> bool {
        let same_machine = |name: &str| {
            // What the server reads too; the kernel answers, no disk does.
            let own = std::fs::read_to_string("/proc/sys/kernel/hostname");
            own.is_ok_and(|own| own.trim() == name.trim())
        };
        let name = self.state.config["hostname"].as_str();
        self.server_is_local() && name.is_none_or(same_machine)
    }

    /// Sends one request about the followed sign-in, unless another is on its way. `flow` is what
    /// it is about, `then` what its success brings.
    fn ask_provider_sign_in(
        &mut self,
        method: &'static str,
        flow: Option<String>,
        mut payload: Value,
        then: Then,
    ) {
        let key = self.provider_sign_in.next_key();
        let followed = self.provider_sign_in.followed.as_mut();
        let Some(followed) = followed.filter(|f| f.pending.is_none()) else {
            return;
        };
        payload["instanceId"] = json!(followed.instance);
        if let Some(flow) = &flow {
            payload["flowId"] = json!(flow);
        }
        followed.failure = None;
        followed.pending = Some(Pending {
            key: key.clone(),
            flow,
            then,
        });
        self.send_request(key, method, payload);
    }

    /// The confirmed sign-out of `instance`; the connection may have dropped before the answer.
    pub(super) fn provider_sign_out(&mut self, instance: &str) {
        let followed = self.provider_sign_in.followed.as_ref();
        if followed.is_some_and(|f| f.instance == instance && f.pending.is_none()) {
            self.ask_provider_sign_in("provider.auth.logout", None, json!({}), Then::Nothing);
        } else {
            self.notify(crate::ui::toasts::Kind::Error, FAILED);
        }
    }

    fn open_sign_in_page(&mut self, page: &str) {
        #[cfg(test)]
        self.provider_sign_in.opened.push(page.to_owned());
        #[cfg(not(test))]
        widgets::open_external(page);
    }

    /// The Account row and the steps under it, from `min`; returns their bottom.
    pub(super) fn provider_account(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        live: &Value,
        min: Pos2,
        width: f32,
    ) -> f32 {
        let server = self.environment_label();
        let followed = self.provider_sign_in.followed.as_ref();
        let chatgpt = keeps_accounts(row);
        let account = if chatgpt {
            Account::of_chatgpt(followed, live)
        } else {
            Account::of(followed, live, &server)
        };
        let (y, act) = self.account_row(ui, row, &account, min, width);
        let place = Rect::from_min_max(
            Pos2::new(min.x + PAD.x, y),
            Pos2::new(min.x + width - PAD.x, y),
        );
        let (mut y, step) = self.account_step(ui, live, &account, place);
        y = self.sign_in_terminal(
            ui,
            Rect::from_min_max(Pos2::new(place.left(), y), place.max),
        );
        let followed = self.provider_sign_in.followed.as_ref();
        let lost = followed.and_then(|f| match &f.lost {
            Some(Lost::Because(why)) => Some(why),
            _ => None,
        });
        if let Some(why) = followed.and_then(|f| f.failure.as_ref()).or(lost) {
            let at = Pos2::new(place.left(), y);
            y += paragraph(ui, &named(why), theme::error(), at, place.width()) + 8.0;
        }
        // The rows above end on their own padding; what follows them needs some.
        if y > place.top() {
            y += PAD.y - 8.0;
        }
        let chosen = if chatgpt {
            let place = Rect::from_min_max(Pos2::new(place.left(), y), place.max);
            let (bottom, chosen) = self.account_list(ui, live, &account, place);
            y = bottom;
            chosen
        } else {
            y = self.account_methods(ui, row, &account, Pos2::new(min.x, y), width);
            None
        };
        if let Some(act) = act.or(step).or(chosen) {
            self.act_on_sign_in(ui, act, live, &server);
        }
        y
    }

    /// "Account": the text, and the buttons beside it, or under it where there is no room.
    fn account_row(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        account: &Account,
        min: Pos2,
        width: f32,
    ) -> (f32, Option<Act>) {
        let mut sizes: Vec<f32> = Vec::new();
        for button in &account.buttons {
            sizes.push(button_width(ui, button.label));
            if matches!(button.act, Act::Open(_)) && account.link.is_some() {
                sizes.push(BUTTON);
            }
        }
        let inner = width - 2.0 * PAD.x;
        let controls = sizes.iter().sum::<f32>() + GAP * sizes.len().saturating_sub(1) as f32;
        let mut shared = split(inner, controls);
        // An account that does not fit beside the buttons has the whole line.
        let email = account.email.as_deref().map_or(0.0, |email| {
            let shown = crate::ui::source_control::redacted_placeholder(email);
            widgets::text_width(ui, &shown, theme::mono(11.0))
        });
        if !sizes.is_empty() && email > shared.text {
            shared = Split {
                text: inner.min(TEXT_MAX),
                under: true,
            };
        }
        let at = min + PAD;
        let text_bottom = self.account_text(ui, row, account, at, shared.text);

        let right = min.x + width - PAD.x;
        let start = if shared.under {
            Pos2::new(at.x, text_bottom + 8.0)
        } else {
            let middle = (at.y + text_bottom) / 2.0;
            Pos2::new(right - controls, (middle - BUTTON / 2.0).round())
        };
        let mut flow = Flow::new(start, right, BUTTON + GAP);
        let mut place =
            |size: f32| Rect::from_min_size(flow.place(size, GAP), Vec2::new(size, BUTTON));
        let mut act = None;
        for button in &account.buttons {
            let rect = place(button_width(ui, button.label));
            if dialog_button_enabled(ui, rect, button.label, None, button.kind, button.enabled) {
                act = Some(button.act.clone());
            }
            if let (Act::Open(_), Some(link)) = (&button.act, &account.link) {
                let rect = place(BUTTON);
                if copy_button(ui, rect, "Copy sign-in link", account.ready) {
                    act = Some(Act::Copy(link.clone()));
                }
            }
        }
        let bottom = if account.buttons.is_empty() {
            text_bottom
        } else {
            text_bottom.max(flow.top() + BUTTON)
        };
        (bottom + PAD.y, act)
    }

    /// The row's title, its text and the server's words on a failure; returns their bottom.
    fn account_text(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        account: &Account,
        at: Pos2,
        width: f32,
    ) -> f32 {
        let muted = theme::muted_foreground();
        let title = font(14.0, Weight::Medium);
        widgets::text(ui, at, account.title, title, theme::foreground(), 20.0);
        let mut y = at.y + 24.0;
        let text = Pos2::new(at.x, y);
        // As the other settings rows' descriptions.
        let faint = theme::alpha(muted, 0.8);
        y += paragraph(ui, &account.text, faint, text, width);
        if let Some(email) = &account.email {
            let small = font(12.0, Weight::Regular);
            let lead = widgets::text_width(ui, &account.text, small) + 6.0;
            let shown = crate::ui::source_control::redacted_placeholder(email);
            let shown = widgets::text_width(ui, &shown, theme::mono(11.0));
            let place = if lead + shown > width {
                y += 18.0;
                Pos2::new(at.x, y - 18.0)
            } else {
                Pos2::new(at.x + lead, text.y)
            };
            let key = format!("provider-account-{}", row.id);
            let tips = ("Click to reveal email", "Click to hide email");
            self.redacted_text(ui, place, width, email, &key, tips);
        }
        if let Some(status) = &account.status {
            y += 4.0 + paragraph(ui, status, muted, Pos2::new(at.x, y + 4.0), width);
        }
        y
    }

    /// What the server waits for, from the top of `place`: a code to enter, the fields to fill.
    fn account_step(
        &mut self,
        ui: &mut Ui,
        live: &Value,
        account: &Account,
        place: Rect,
    ) -> (f32, Option<Act>) {
        let mut y = place.top();
        let Some(followed) = self.provider_sign_in.followed.as_mut() else {
            return (y, None);
        };
        let at_step = followed.step();
        let has_page = followed.page().is_some();
        let Followed { state, typed, .. } = followed;
        let typed = typed.at(at_step, ui.ctx());
        // Claude's sign-in ends on a page that shows a code, whatever its state says.
        let claude = live["driver"] == "claudeAgent";
        let (fields, submit) = match Ask::of(state) {
            Ask::DeviceCode(code) => return device_code(ui, code, place),
            Ask::Credentials(fields) => (fields, Act::Credentials),
            Ask::Browser {
                callback: true,
                code,
                ..
            } if has_page => {
                let mut field = callback_field(claude || code);
                // It holds what connects the account.
                field.secret |= account.title == accounts::TITLE;
                (vec![field], Act::Complete)
            }
            Ask::Nothing | Ask::Unknown(_) if has_page => {
                (vec![callback_field(claude)], Act::Complete)
            }
            _ => return (y, None),
        };
        let mut entered = false;
        for field in &fields {
            let label = font(14.0, Weight::Regular);
            let label = widgets::galley(
                ui,
                &named(field.label),
                label,
                theme::foreground(),
                20.0,
                place.width(),
            );
            let height = label.size().y;
            let at = Pos2::new(place.left(), y);
            ui.painter().galley(at, label, theme::foreground());
            y += height + 4.0;
            let size = Vec2::new(place.width().min(TEXT_MAX), BUTTON);
            let rect = Rect::from_min_size(Pos2::new(place.left(), y), size);
            let id = field_id(&typed.step, field.name);
            let value = typed.values.entry(field.name.to_owned()).or_default();
            entered |= text_field(ui, rect, id, value, field.secret, account.ready);
            y += BUTTON + 8.0;
        }
        // A form of credentials may leave any field empty: its provider says which it needs.
        let filled = matches!(submit, Act::Credentials)
            || typed.values.values().any(|value| !value.trim().is_empty());
        let label = match submit {
            Act::Credentials => "Connect",
            _ => "Continue",
        };
        let size = Vec2::new(button_width(ui, label), BUTTON);
        let button = Rect::from_min_size(Pos2::new(place.left(), y), size);
        let enabled = account.ready && filled;
        let clicked = ui
            .push_id("provider-sign-in-step", |ui| {
                dialog_button_enabled(ui, button, label, None, Kind::Outline, enabled)
            })
            .inner;
        let act = (enabled && (clicked || entered)).then_some(submit);
        (y + BUTTON + 8.0, act)
    }

    /// The choice of a method where the provider has several, in a row of its own.
    fn account_methods(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        account: &Account,
        min: Pos2,
        width: f32,
    ) -> f32 {
        let followed = self.provider_sign_in.followed.as_ref();
        let Some(followed) = followed.filter(|_| !account.active) else {
            return min.y;
        };
        let options = followed.methods();
        // The provider's own choice, and one method or none: nothing to choose.
        if options.len() < 3 {
            return min.y;
        }
        let method = Row {
            id: format!("provider:{}:signInMethod", row.id),
            title: "Sign-in method".into(),
            description: String::new(),
            status: None,
            layers: false,
            reset: false,
            control: Control::Select {
                value: followed.method.clone(),
                options,
                width: 176.0,
                icon: None,
            },
        };
        let height = row_height(ui, &method, width + 2.0);
        let place = Rect::from_min_size(min, Vec2::new(width, height));
        let line = Stroke::new(1.0, row_divider());
        ui.painter().hline(place.x_range(), place.top(), line);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(place));
        if !account.ready {
            child.disable();
        }
        if let Some(RowAction::Select(chosen)) = self.settings_row(&mut child, place, &method, true)
            && let Some(followed) = self.provider_sign_in.followed.as_mut()
        {
            followed.method = chosen;
        }
        place.bottom()
    }

    fn act_on_sign_in(&mut self, ui: &Ui, act: Act, live: &Value, server: &str) {
        let Some(followed) = self.provider_sign_in.followed.as_mut() else {
            return;
        };
        let flow = followed.flow().map(str::to_owned);
        let consent = matches!(Ask::of(&followed.state), Ask::Browser { consent: true, .. });
        match act {
            Act::Follow => {
                let instance = followed.instance.clone();
                self.subscribe_to_sign_in(ui.ctx(), &instance, live);
            }
            Act::SignIn => self.start_provider_sign_in(),
            Act::UseCode => {
                followed.by_code = true;
                let then = Then::StartAgain;
                self.ask_provider_sign_in("provider.auth.cancel", flow, json!({}), then);
            }
            Act::Open(page) => match web_url(&page) {
                None => {
                    let refused =
                        "This sign-in link is not a web address, so it was not opened.".to_owned();
                    followed.failure = Some(refused);
                }
                Some(page) if consent => self.accept_sign_in_page(flow, Then::Open(page)),
                Some(page) => {
                    followed.failure = None;
                    self.open_sign_in_page(&page);
                }
            },
            Act::Copy(text) => {
                ui.ctx().copy_text(text);
                if consent {
                    self.accept_sign_in_page(flow, Then::Nothing);
                }
            }
            Act::Cancel => {
                self.ask_provider_sign_in("provider.auth.cancel", flow, json!({}), Then::Nothing);
            }
            Act::SignOut => {
                let name = live["displayName"].as_str().or(live["driver"].as_str());
                self.confirm = Some(Confirm {
                    title: format!(
                        "Sign out of {} on {server}?",
                        named(name.unwrap_or("this provider"))
                    ),
                    message: "This stops running threads that share this sign-in. \
                        Thread history is kept."
                        .into(),
                    confirm_label: "Sign out",
                    command: json!({"type": SIGN_OUT_COMMAND, "instanceId": followed.instance}),
                    more: Vec::new(),
                });
            }
            Act::Docs(page) => self.open_sign_in_page(&page),
            Act::Choose(open) => self.choose_account(open),
            Act::Connect(method) => self.connect_account(method),
            Act::RemoveAccount(method) => {
                let method = json!({"methodId": method});
                let then = Then::Removed;
                self.ask_provider_sign_in("provider.auth.removeMethod", None, method, then);
            }
            Act::Complete => {
                let typed = followed.typed.values.values().next();
                let answer = json!({"callbackUrl": typed.map_or("", |typed| typed.trim())});
                followed.typed.forget(ui.ctx());
                self.ask_provider_sign_in("provider.auth.complete", flow, answer, Then::Nothing);
            }
            Act::Credentials => {
                let typed = followed.typed.values.iter();
                let values: serde_json::Map<String, Value> = typed
                    .map(|(name, value)| (name.clone(), json!(value.as_str())))
                    .collect();
                followed.typed.forget(ui.ctx());
                self.respond_to_sign_in(
                    flow,
                    json!({"type": "credentials", "values": values}),
                    Then::Nothing,
                );
            }
        }
    }

    /// Tells the server that the user goes to the page, which it waits for before it lets the
    /// page end the sign-in.
    fn accept_sign_in_page(&mut self, flow: Option<String>, then: Then) {
        self.respond_to_sign_in(flow, json!({"type": "browser", "action": "accept"}), then);
    }

    fn respond_to_sign_in(&mut self, flow: Option<String>, response: Value, then: Then) {
        let followed = self.provider_sign_in.followed.as_ref();
        let interaction = followed.map(|f| f.state["interaction"]["id"].clone());
        let payload = json!({"interactionId": interaction, "response": response});
        self.ask_provider_sign_in("provider.auth.respond", flow, payload, then);
    }
}

impl ProviderSignIn {
    /// Whether a sign-in goes on for the provider on screen, whoever began it.
    pub(super) fn is_active(&self) -> bool {
        self.followed.as_ref().is_some_and(Followed::is_active)
    }

    /// Whether the sign-in of `instance` runs in a terminal of the page. What the server says of
    /// the provider meanwhile does not end it.
    pub(super) fn runs_program(&self, instance: &str) -> bool {
        let followed = self.followed.as_ref().filter(|f| f.instance == instance);
        followed.is_some_and(|f| f.program.is_some())
    }

    fn next_key(&mut self) -> String {
        self.asked += 1;
        format!("{KEY}{}", self.asked)
    }
}

/// The address the browser ended on, or the code its page shows.
fn callback_field(code: bool) -> Field<'static> {
    Field {
        name: "callback",
        label: if code {
            "Paste the code"
        } else {
            "If the final localhost page does not load, paste its full URL here."
        },
        secret: code,
    }
}

/// "Enter code … in your browser.", with the code to copy, from the top of `place`.
fn device_code(ui: &mut Ui, code: &str, place: Rect) -> (f32, Option<Act>) {
    let muted = theme::muted_foreground();
    let regular = || font(14.0, Weight::Regular);
    let mut sentence = LayoutJob::default();
    let mut say = |text: &str, font, color| {
        sentence.append(text, 0.0, widgets::format(font, color, 20.0));
    };
    say("Enter code ", regular(), muted);
    say(&named(code), theme::mono(14.0), theme::foreground());
    say(" in your browser.", regular(), muted);
    sentence.wrap.max_width = (place.width() - BUTTON - 5.0).max(1.0);
    let sentence = ui.fonts_mut(|fonts| fonts.layout_job(sentence));
    let size = sentence.size();
    let at = place.min + Vec2::new(0.0, 4.0);
    ui.painter().galley(at, sentence, muted);
    let copy = place.min + Vec2::new(size.x + 5.0, 0.0);
    let copy = Rect::from_min_size(copy, Vec2::splat(BUTTON));
    let copied = copy_button(ui, copy, "Copy code", true);
    let act = copied.then(|| Act::Copy(code.to_owned()));
    (place.top() + size.y + 16.0, act)
}

pub(super) fn copy_button(ui: &mut Ui, rect: Rect, tooltip: &str, enabled: bool) -> bool {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    if !enabled {
        child.disable();
    }
    let muted = theme::muted_foreground();
    let id = ("provider-sign-in-copy", tooltip);
    widgets::icon_button(&mut child, rect, id, "copy", 14.0, muted, tooltip).clicked()
}

pub(super) fn button_width(ui: &Ui, label: &str) -> f32 {
    (widgets::text_width(ui, label, font(14.0, Weight::Medium)) + 24.0).ceil()
}

/// A wrapped text of the row, 12px on 18px lines; returns its height.
pub(super) fn paragraph(ui: &Ui, text: &str, color: Color32, at: Pos2, width: f32) -> f32 {
    let galley = widgets::galley(
        ui,
        text,
        font(12.0, Weight::Regular),
        color,
        18.0,
        width.max(1.0),
    );
    let height = galley.size().y;
    ui.painter().galley(at, galley, color);
    height
}

/// A field of a step, masked when `secret`; true when Enter left it.
fn text_field(
    ui: &mut Ui,
    rect: Rect,
    id: egui::Id,
    text: &mut String,
    secret: bool,
    enabled: bool,
) -> bool {
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        theme::control_surface(),
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    let inner = rect.shrink2(Vec2::new(10.0, 4.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    let edit = child.add_enabled(
        enabled,
        egui::TextEdit::singleline(text)
            .id(id)
            .password(secret)
            .char_limit(TYPED_MAX)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(font(14.0, Weight::Regular))
            .text_color(theme::foreground())
            .desired_width(inner.width()),
    );
    edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

#[cfg(test)]
mod tests;
