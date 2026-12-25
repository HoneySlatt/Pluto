//! Installs the program of a provider where the server can (`ProviderSetupSection.tsx`).
//!
//! What the server will run or download is said before the button that asks for it, which T3's
//! settings do not do. The server tells how far it is, and in the end what went wrong, but never
//! what a script writes: so the last thing it said stays beside a failure.
//!
//! The installation is the server's: it goes on when the page closes.
use eframe::egui::{CornerRadius, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::provider_setup::{Installation, Phase, Source};
use serde_json::{Value, json};

use super::add_instance::Kind;
use super::setup::{Offer, keeps_accounts, setup_row};
use super::sign_in::{GAP, Lost, PAD, copy_button, paragraph};
use super::{InstanceRow, driver_meta};
use crate::app::App;
use crate::protocol::{Action, UNKNOWN_REQUEST, UNNAMED_ERROR};
use crate::theme;
use crate::ui::settings::TEXT_MAX;
use crate::ui::thread_menu::Confirm;
use crate::ui::widgets;

const KEY: &str = "provider-install:";
/// The command of a confirmed removal, for `App::provider_act_confirmed`.
pub(super) const REMOVE_COMMAND: &str = "pluto.provider.remove-runtime";
const FAILED: &str = "Provider setup failed. Try again.";

/// The installation of the instance on screen.
#[derive(Default)]
pub(crate) struct ProviderInstall {
    followed: Option<Followed>,
    /// Numbers the subscriptions and the requests, so that a late answer matches nothing.
    asked: u64,
    /// The row was drawn since the last `settle_provider_install`.
    drawn: bool,
}

struct Followed {
    instance: String,
    /// The subscription.
    key: String,
    /// What the provider was when the subscription was opened: one that failed may not now.
    standing: (Value, Value),
    state: Option<Installation>,
    /// The last thing said of the installation while it ran.
    last: Option<Installation>,
    /// Why no more state comes.
    lost: Option<Lost>,
    /// The one request on its way.
    pending: Option<String>,
    failure: Option<String>,
}

#[derive(Clone)]
enum Act {
    Follow,
    Install,
    Cancel(String),
    Remove,
}

impl Followed {
    /// A value of the subscription, or its end; whether an installation has just ended.
    fn hear(&mut self, result: &Result<Value, String>) -> bool {
        let lost = match result {
            Ok(state) => match Installation::read(state) {
                Some(state) => {
                    let active = state.phase.is_active();
                    if active {
                        self.last = Some(state.clone());
                    } else if !matches!(state.phase, Phase::Failed | Phase::Cancelled) {
                        self.last = None;
                    }
                    if state.phase == Phase::Succeeded {
                        // What was refused meanwhile no longer matters.
                        self.failure = None;
                    }
                    let before = self.state.replace(state);
                    self.lost = None;
                    return !active && before.is_some_and(|state| state.phase.is_active());
                }
                None if state.is_null() => {
                    Lost::Because("The server stopped following this installation.".into())
                }
                None => Lost::Because("The state of this installation could not be read.".into()),
            },
            Err(error) if error == UNKNOWN_REQUEST => Lost::Unknown,
            Err(error) => Lost::Because(error.clone()),
        };
        self.state = None;
        self.lost = Some(lost);
        false
    }
}

fn standing(live: &Value) -> (Value, Value) {
    (live["installed"].clone(), live["setup"].clone())
}

/// What the row says and offers.
struct Runtime {
    text: String,
    /// What a press would run, or runs.
    source: Option<Source>,
    /// Said in the place of the offer.
    note: Option<&'static str>,
    progress: Option<f32>,
    /// What went wrong, and how far the installation was.
    failure: Vec<String>,
    offers: Vec<Offer<Act>>,
}

impl Runtime {
    fn of(followed: &Followed, row: &InstanceRow, live: &Value, config: &Value) -> Self {
        let name = program_name(row, live);
        let managed = keeps_accounts(row);
        let state = followed.state.as_ref();
        let custom = !managed && custom_binary(row);
        let present = state.is_some_and(|state| state.installed.is_some());
        // A Codex that the server manages is the server's own, whatever else the machine has.
        let installed = if managed {
            present
        } else {
            live["installed"] == true || (present && !custom)
        };
        let active = state.is_some_and(|state| state.phase.is_active());
        let text = match state {
            None if followed.lost.is_some() => format!("Install and manage {name}."),
            None => format!("Checking {name}."),
            Some(state) if active => progress_text(state, &name),
            Some(_) if installed => "Installed.".to_owned(),
            Some(_) if custom => format!("The configured {name} binary is unavailable."),
            Some(state) => match state.total {
                Some(total) => format!("{} MB download.", total.div_ceil(1_000_000)),
                None => "Not installed.".to_owned(),
            },
        };

        // One that the server downloaded and that no longer runs is downloaded again.
        let kept = state.is_some_and(|state| state.can_remove);
        let source = Source::of(&row.driver, managed, installed || kept, config);
        let can_install = live["setup"]["canInstall"] == true && !custom;
        let newer = state.is_some_and(|state| {
            state.installed.is_some() && state.version.is_some() && state.version != state.installed
        });
        let wanted = match row.driver.as_str() {
            // The program that is there serves; the server updates only its own.
            _ if managed => !installed || (newer && !state.is_some_and(|state| state.local)),
            // The server can keep one beside that of the machine, and installs its own again.
            "antigravity" => true,
            // Its script stops at a program that is there.
            _ => !installed,
        };
        let label = match state {
            Some(state) if state.installed.is_some() && newer => format!("Update {name}"),
            Some(state) if state.installed.is_some() => format!("Reinstall {name}"),
            Some(state) if matches!(state.phase, Phase::Failed | Phase::Cancelled) => {
                "Retry installation".to_owned()
            }
            _ if installed => "Install managed runtime".to_owned(),
            _ => format!("Install {name}"),
        };
        let ready = followed.pending.is_none() && followed.lost.is_none();
        let offered = can_install && wanted && state.is_some() && !active;
        let mut offers = Vec::new();
        if matches!(followed.lost, Some(Lost::Because(_))) {
            offers.push(Offer::new(Act::Follow, "Try again", Kind::Outline, true));
        }
        if let Some(operation) = state.filter(|_| active).and_then(|s| s.operation.clone()) {
            let cancel = Act::Cancel(operation);
            offers.push(Offer::new(
                cancel,
                "Cancel installation",
                Kind::Outline,
                ready,
            ));
        } else if offered && source.is_some() {
            offers.push(Offer::new(Act::Install, label, Kind::Outline, ready));
        }
        if kept && !active {
            offers.push(Offer::new(Act::Remove, "Remove", Kind::GhostMuted, ready));
        }

        let failed = state.filter(|state| !active && state.message.is_some());
        let mut failure = Vec::new();
        if let Some(message) = failed.and_then(|state| state.message.clone()) {
            failure.push(message);
        }
        if let Some(last) = followed.last.as_ref().filter(|_| !active) {
            failure.push(format!("It stopped at: {}", progress_text(last, &name)));
        }
        Self {
            text,
            source: source.filter(|_| offered || active),
            note: if custom {
                Some("Uses the custom binary path below. Installation keeps that path.")
            } else if offered && source.is_none() {
                Some(
                    "The server can install this program, but this client does not know from \
                     where, so it does not offer it.",
                )
            } else if !installed && !can_install && state.is_some() {
                Some(
                    "Automatic installation unavailable. Set a binary path or use another \
                     environment.",
                )
            } else {
                None
            },
            progress: state
                .filter(|state| state.phase == Phase::Downloading)
                .and_then(|state| Some(state.downloaded as f32 / state.total? as f32)),
            failure,
            offers,
        }
    }
}

/// How far an installation that runs is.
fn progress_text(state: &Installation, name: &str) -> String {
    let megabytes = |bytes: u64| format!("{:.1}", bytes as f64 / 1_000_000.0);
    match (&state.phase, state.total) {
        // The server counts nothing of what a script downloads.
        (Phase::Downloading, None) if state.downloaded == 0 => format!("Installing {name}."),
        (Phase::Downloading, None) => format!("Downloading {} MB.", megabytes(state.downloaded)),
        (Phase::Downloading, Some(total)) => format!(
            "Downloading {} MB of {} MB.",
            megabytes(state.downloaded),
            megabytes(total)
        ),
        (Phase::Extracting, _) => format!("Extracting {name}."),
        (Phase::Other(phase), _) => {
            format!("The installation is in a state this client does not know (`{phase}`).")
        }
        _ => format!("Checking {name}."),
    }
}

fn program_name(row: &InstanceRow, live: &Value) -> String {
    let known = driver_meta(&row.driver).map(|driver| driver.1);
    let name = known.or(live["displayName"].as_str());
    name.unwrap_or(&row.driver).to_owned()
}

/// Whether the instance runs a program that the user named, which no installation replaces.
fn custom_binary(row: &InstanceRow) -> bool {
    let path = row.instance["config"]["binaryPath"].as_str();
    // The server offers the installation of the others only for the default command.
    row.driver == "antigravity" && path.is_some_and(|path| !path.trim().is_empty())
}

impl App {
    /// Follows the installation of `row`'s program while its row is drawn; false when there is
    /// nothing to show of it.
    pub(super) fn follow_provider_install(&mut self, row: &InstanceRow, live: &Value) -> bool {
        // Antigravity has the row whatever the server can do, as the server may keep a program for
        // it.
        let shown = live["setup"]["canInstall"] == true
            || (row.driver == "antigravity" && live["setup"].is_object());
        if !shown {
            return false;
        }
        self.provider_install.drawn = true;
        let followed = self.provider_install.followed.as_ref();
        let current = followed.is_some_and(|f| {
            f.instance == row.id && (f.lost.is_none() || f.standing == standing(live))
        });
        if !current && self.connected() {
            self.subscribe_to_install(&row.id, live);
        }
        let followed = self.provider_install.followed.as_ref();
        followed.is_some_and(|f| !matches!(f.lost, Some(Lost::Unknown)))
    }

    fn subscribe_to_install(&mut self, instance: &str, live: &Value) {
        self.leave_provider_install();
        let key = self.provider_install.next_key();
        self.provider_install.followed = Some(Followed {
            instance: instance.to_owned(),
            key: key.clone(),
            standing: standing(live),
            state: None,
            last: None,
            lost: None,
            pending: None,
            failure: None,
        });
        self.send(Action::Stream {
            key,
            method: "provider.install.subscribe",
            payload: json!({"instanceId": instance}),
        });
    }

    /// Stops following once the row is no longer drawn, or the connection dropped.
    pub(super) fn settle_provider_install(&mut self) {
        let drawn = std::mem::take(&mut self.provider_install.drawn);
        if !(drawn && self.connected()) {
            self.leave_provider_install();
        }
    }

    pub(super) fn leave_provider_install(&mut self) {
        if let Some(followed) = self.provider_install.followed.take() {
            self.send(Action::StopStream(followed.key));
        }
    }

    /// What the subscription and the requests bring; a late answer matches neither.
    pub(crate) fn provider_install_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if !key.starts_with(KEY) {
            return false;
        }
        let Some(followed) = self.provider_install.followed.as_mut() else {
            return true;
        };
        if followed.key == key {
            if followed.hear(result) {
                let instance = followed.instance.clone();
                self.read_provider_again(&instance);
            }
        } else if followed.pending.take_if(|pending| pending == key).is_some()
            && let Err(error) = result
        {
            let unnamed = error == UNNAMED_ERROR;
            followed.failure = Some(if unnamed { FAILED } else { error }.to_owned());
        }
        true
    }

    /// Asks for one thing about the followed installation, unless another is on its way.
    fn ask_provider_install(&mut self, method: &'static str, operation: Option<String>) {
        let key = self.provider_install.next_key();
        let followed = self.provider_install.followed.as_mut();
        let Some(followed) = followed.filter(|f| f.pending.is_none()) else {
            return;
        };
        let mut payload = json!({"instanceId": followed.instance});
        if let Some(operation) = operation {
            payload["operationId"] = json!(operation);
        }
        followed.failure = None;
        followed.pending = Some(key.clone());
        self.send_request(key, method, payload);
    }

    /// The confirmed removal of the program that the server downloaded for `instance`.
    pub(super) fn remove_provider_runtime(&mut self, instance: &str) {
        let followed = self.provider_install.followed.as_ref();
        if followed.is_some_and(|f| f.instance == instance && f.pending.is_none()) {
            self.ask_provider_install("provider.install.remove", None);
        } else {
            self.notify(crate::ui::toasts::Kind::Error, FAILED);
        }
    }

    /// "Runtime": the program's state, its installation and where it comes from, from `min`;
    /// returns its bottom.
    pub(super) fn provider_runtime(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        live: &Value,
        min: Pos2,
        width: f32,
    ) -> f32 {
        let server = self.environment_label();
        let busy = self.provider_sign_in.is_active();
        let Some(followed) = self.provider_install.followed.as_ref() else {
            return min.y;
        };
        let mut runtime = Runtime::of(followed, row, live, &self.state.config);
        for offer in &mut runtime.offers {
            // The program that signs in is the one that would be replaced.
            offer.enabled &= !(busy && matches!(offer.act, Act::Install | Act::Remove));
        }
        let name = program_name(row, live);
        let (mut y, act) = setup_row(ui, "Runtime", &runtime.text, &runtime.offers, min, width);
        let (left, inner) = (min.x + PAD.x, width - 2.0 * PAD.x);
        let muted = theme::muted_foreground();
        if let Some(progress) = runtime.progress {
            let track = Rect::from_min_size(Pos2::new(left, y - 4.0), Vec2::new(inner, 4.0));
            let round = CornerRadius::same(2);
            ui.painter().rect_filled(track, round, theme::overlay(0.08));
            let done = Vec2::new(inner * progress.clamp(0.0, 1.0), 4.0);
            let done = Rect::from_min_size(track.min, done);
            ui.painter().rect_filled(done, round, theme::primary());
            y += 8.0;
        }
        let say = |ui: &Ui, text: &str, color, y: &mut f32| {
            let room = inner.min(TEXT_MAX);
            *y += paragraph(ui, text, color, Pos2::new(left, *y), room) + 6.0;
        };
        let before = y;
        match runtime.source {
            Some(Source::Script { command, fallback }) => {
                let runs = format!("The server runs this script of its maker on {server}:");
                say(ui, &runs, muted, &mut y);
                y += command_box(ui, command, Pos2::new(left, y), inner) + 6.0;
                if let Some(site) = fallback {
                    let then = format!("If it fails, the server downloads {name} from {site}.");
                    say(ui, &then, muted, &mut y);
                }
            }
            Some(Source::Download(site)) => {
                let version = followed.state.as_ref().and_then(|s| s.version.as_deref());
                let version = version.map_or(String::new(), |version| format!(" {version}"));
                let from = format!(
                    "The server downloads {name}{version} from {site} to {server}, for its own \
                     use."
                );
                say(ui, &from, muted, &mut y);
            }
            None => {}
        }
        if let Some(note) = runtime.note {
            say(ui, note, muted, &mut y);
        }
        let lost = match &followed.lost {
            Some(Lost::Because(why)) => Some(why),
            _ => None,
        };
        let refused = followed.failure.as_ref().or(lost);
        for text in runtime.failure.iter().chain(refused) {
            say(ui, text, theme::error(), &mut y);
        }
        if y > before {
            y += PAD.y - 6.0;
        }
        if let Some(act) = act {
            self.act_on_install(act, row, live, &name, &server);
        }
        y
    }

    fn act_on_install(
        &mut self,
        act: Act,
        row: &InstanceRow,
        live: &Value,
        name: &str,
        server: &str,
    ) {
        match act {
            Act::Follow => self.subscribe_to_install(&row.id, live),
            Act::Install => self.ask_provider_install("provider.install.start", None),
            Act::Cancel(operation) => {
                self.ask_provider_install("provider.install.cancel", Some(operation));
            }
            Act::Remove => {
                self.confirm = Some(Confirm {
                    title: format!("Remove the downloaded {name} runtime from {server}?"),
                    message: "The sign-in and thread history are kept.".into(),
                    confirm_label: "Remove",
                    command: json!({"type": REMOVE_COMMAND, "instanceId": row.id}),
                    more: Vec::new(),
                });
            }
        }
    }
}

impl ProviderInstall {
    fn next_key(&mut self) -> String {
        self.asked += 1;
        format!("{KEY}{}", self.asked)
    }
}

/// A command as it is run, with a button that copies it; returns its height.
fn command_box(ui: &mut Ui, command: &str, at: Pos2, width: f32) -> f32 {
    const COPY: f32 = 28.0;
    let text = widgets::galley(
        ui,
        command,
        theme::mono(12.0),
        theme::foreground(),
        18.0,
        (width - 24.0 - COPY - GAP).max(1.0),
    );
    let size = Vec2::new(width, (text.size().y + 12.0).max(COPY + 4.0));
    let frame = Rect::from_min_size(at, size);
    ui.painter().rect(
        frame,
        CornerRadius::same(8),
        theme::overlay(0.04),
        Stroke::new(1.0, theme::border()),
        StrokeKind::Inside,
    );
    let middle = frame.center().y;
    let place = Pos2::new(at.x + 12.0, (middle - text.size().y / 2.0).round());
    ui.painter().galley(place, text, theme::foreground());
    let copy = Pos2::new(frame.right() - 2.0 - COPY, (middle - COPY / 2.0).round());
    let copy = Rect::from_min_size(copy, Vec2::splat(COPY));
    if copy_button(ui, copy, "Copy command", true) {
        ui.ctx().copy_text(command.to_owned());
    }
    size.y
}

#[cfg(test)]
mod tests;
