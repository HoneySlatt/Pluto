//! The terminal of a sign-in (`ProviderAuthTerminal.tsx`): the provider's own command runs on the
//! server, which tells what it writes and takes what is typed, one part after the other. It is drawn
//! by the terminals of the threads (`App::lent_terminal`).
//!
//! What is typed may be a password. It waits here until the server has taken what came before, and
//! is wiped as it leaves, when the server refuses a part, and when the step or the page ends; what
//! the client says of a failure is its own words, never the server's, which could quote it. The
//! copies that egui's events, the clipboard and the request to the server hold are not wiped.
use eframe::egui::{CornerRadius, Rect, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::provider_setup::{first_units, unread};
use serde_json::{Value, json};
use zeroize::{Zeroize, Zeroizing};

use super::{Ask, Followed, Then};
use crate::app::App;
use crate::theme;
use crate::ui::terminal_surface::Loan;

/// `h-64`.
const HEIGHT: f32 = 256.0;
/// The UTF-16 units of one answer (`ProviderAuthResponse`).
const PART: usize = 4_096;
/// What may wait for the server. The room is taken at once: a text that grows would leave copies.
const WAITING: usize = 64 * 1024;
/// The largest size that the server gives a program.
const LARGEST: (usize, usize) = (500, 200);

const REFUSED: &str = "Could not send input to the provider sign-in terminal.";
const FULL: &str =
    "The provider's program does not read what is typed: the last of it was not sent.";

/// The program of one step of the sign-in.
pub(super) struct Program {
    /// `Followed::step`.
    step: String,
    /// The UTF-16 units of its output that the terminal has.
    read: u64,
    /// It ran before this page followed it: what it asked of a terminal then was answered then.
    resumed: bool,
    waiting: Zeroizing<String>,
    /// The size of the terminal, once drawn, the one last sent, and the one that the server took.
    size: (usize, usize),
    told: (usize, usize),
    taken: (usize, usize),
    /// The request on its way.
    sending: Option<String>,
}

impl Program {
    fn new(step: String, resumed: bool) -> Self {
        Self {
            step,
            read: 0,
            resumed,
            waiting: Zeroizing::default(),
            size: (0, 0),
            told: (0, 0),
            taken: (0, 0),
            sending: None,
        }
    }

    /// The terminal's key, which is no thread's.
    fn terminal(&self) -> String {
        format!("sign-in:{}", self.step)
    }

    /// Keeps `typed` until the server takes it; false when there is no room left.
    fn push(&mut self, typed: &str) -> bool {
        if self.waiting.len() + typed.len() > WAITING {
            return false;
        }
        if !typed.is_empty() {
            let room = WAITING - self.waiting.len();
            self.waiting.reserve_exact(room);
            self.waiting.push_str(typed);
        }
        true
    }

    /// The next answer: the start of what waits, and the size when it changed. One that the server
    /// refused goes with the next change, not again by itself.
    fn next(&mut self) -> Option<Value> {
        let resized = self.size != self.told;
        if self.sending.is_some() || (self.waiting.is_empty() && !resized) {
            return None;
        }
        let end = first_units(&self.waiting, PART);
        let mut answer = json!({"type": "terminal", "data": &self.waiting[..end]});
        self.waiting.drain(..end);
        if resized || self.size != self.taken {
            let (columns, rows) = self.size;
            answer["size"] = json!({"cols": columns, "rows": rows});
            self.told = self.size;
        }
        Some(answer)
    }
}

impl Followed {
    /// Whether the sign-in asked for runs in a terminal, or may, as the server says nothing of its
    /// method. `own`: the provider's own choice of one, where its settings have it.
    fn leads_to_terminal(&self, own: Option<&str>) -> bool {
        let chosen = Some(self.method.as_str()).filter(|method| !method.is_empty());
        let chosen = chosen.or(own.filter(|own| !own.is_empty()));
        let mut methods = self.state["methods"].as_array().into_iter().flatten();
        // The server takes the first one where nothing says another (`providerAuthFlow.ts`).
        let method = methods.find(|method| chosen.is_none_or(|id| method["id"] == id));
        let kind = method.and_then(|method| method["type"].as_str());
        kind.is_none_or(|kind| kind == "terminal")
    }

    /// The step of the terminal that this client's sign-in waits in.
    fn terminal_step(&self) -> Option<String> {
        let waits = matches!(Ask::of(&self.state), Ask::Terminal);
        (waits && self.flow().is_some()).then(|| self.step())
    }

    /// Follows the state just heard: the program of a step that is over goes, and the key of its
    /// terminal comes back. `first`: nothing was known of the sign-in before.
    pub(super) fn hear_terminal(&mut self, first: bool) -> Option<String> {
        let step = self.terminal_step();
        let ended = self
            .program
            .take_if(|program| Some(&program.step) != step.as_ref());
        if let Some(step) = step
            && self.program.is_none()
        {
            self.program = Some(Program::new(step, first));
            self.reads_again = true;
        }
        ended.map(|program| program.terminal())
    }
}

impl App {
    /// The terminal of the step from the top of `place`; returns the bottom of it.
    pub(super) fn sign_in_terminal(&mut self, ui: &mut Ui, place: Rect) -> f32 {
        let Some(followed) = self.provider_sign_in.followed.as_mut() else {
            return place.top();
        };
        let interaction = &followed.state["interaction"];
        let Some(program) = followed.program.as_mut() else {
            return place.top();
        };
        let output = interaction["output"].as_str().unwrap_or_default();
        let offset = interaction["outputOffset"].as_u64();
        let (new, over) = unread(output, offset, program.read);
        let answered = std::mem::take(&mut program.resumed);
        let (key, new) = (program.terminal(), new.to_owned());
        program.read = offset.unwrap_or_else(|| output.encode_utf16().count() as u64);

        let frame = Rect::from_min_size(place.min, Vec2::new(place.width(), HEIGHT));
        let loan = Loan {
            key: &key,
            name: "Provider sign-in terminal",
            output: &new,
            over,
            answered,
        };
        let lent = self.lent_terminal(ui, frame.shrink(1.0), &loan);
        ui.painter().rect_stroke(
            frame,
            CornerRadius::same(8),
            Stroke::new(1.0, theme::border()),
            StrokeKind::Inside,
        );
        if let Some(followed) = self.provider_sign_in.followed.as_mut()
            && let Some(program) = followed.program.as_mut()
        {
            let (columns, rows) = lent.size;
            program.size = (columns.min(LARGEST.0), rows.min(LARGEST.1));
            if !program.push(&lent.typed) {
                followed.failure = Some(FULL.into());
            }
        }
        self.send_to_program();
        if let Some(page) = lent.link {
            self.open_sign_in_page(&page);
        }
        frame.bottom() + 8.0
    }

    /// Sends what waits for the program, unless the server still has to take what was sent before:
    /// it refuses two at once.
    fn send_to_program(&mut self) {
        let key = self.provider_sign_in.next_key();
        let Some(followed) = self.provider_sign_in.followed.as_mut() else {
            return;
        };
        let Some(program) = followed.program.as_mut() else {
            return;
        };
        let Some(answer) = program.next() else {
            return;
        };
        program.sending = Some(key.clone());
        let payload = json!({"instanceId": followed.instance, "flowId": followed.state["flowId"],
            "interactionId": followed.state["interaction"]["id"], "response": answer});
        self.send_request(key, "provider.auth.respond", payload);
    }

    /// The server answered a part, when `key` is its request: the next one goes, unless it was
    /// refused.
    pub(super) fn program_answered(&mut self, key: &str, taken: bool) -> bool {
        let Some(followed) = self.provider_sign_in.followed.as_mut() else {
            return false;
        };
        let program = followed.program.as_mut();
        let Some(program) = program.filter(|program| program.sending.as_deref() == Some(key))
        else {
            return false;
        };
        program.sending = None;
        if taken {
            program.taken = program.told;
            followed.failure.take_if(|failure| failure == REFUSED);
        } else {
            program.waiting.zeroize();
            followed.failure = Some(REFUSED.into());
        }
        self.send_to_program();
        true
    }

    /// The page leaves `followed`: the program ends with it, and what is typed for it is wiped. One
    /// that was asked for and does not show yet would run unseen: it is cancelled too, once the
    /// server has told its flow.
    pub(super) fn leave_terminal(&mut self, followed: &mut Followed) {
        if let Some(program) = followed.program.take() {
            self.return_terminal(&program.terminal());
            self.cancel_left_sign_in(&followed.instance, followed.flow());
            return;
        }
        let starts = followed.state["phase"] == "starting";
        if followed.is_active() && !starts {
            // Its step is known, and has no terminal.
            return;
        }
        let starting = followed.flow().filter(|_| starts);
        let begun = followed.pending.as_ref();
        let begun = begun.filter(|pending| matches!(pending.then, Then::Begun));
        if starting.is_none() && begun.is_none() {
            return;
        }
        let saved = self.saved_instance(&followed.instance);
        let own = saved
            .as_ref()
            .and_then(|saved| saved["config"]["authMethodId"].as_str());
        if !followed.leads_to_terminal(own) {
            return;
        }
        if starting.is_some() {
            self.cancel_left_sign_in(&followed.instance, starting);
        } else if let Some(begun) = begun.filter(|_| self.connected()) {
            let left = &mut self.provider_sign_in.left;
            left.insert(begun.key.clone(), followed.instance.clone());
        }
    }

    fn cancel_left_sign_in(&mut self, instance: &str, flow: Option<&str>) {
        let key = self.provider_sign_in.next_key();
        let cancelled = json!({"instanceId": instance, "flowId": flow});
        self.send_request(key, "provider.auth.cancel", cancelled);
    }

    /// The server answered the start of a sign-in that was left meanwhile, when `key` is its
    /// request.
    pub(super) fn left_sign_in_answered(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        let Some(instance) = self.provider_sign_in.left.remove(key) else {
            return false;
        };
        let flow = result.as_ref().ok();
        if let Some(flow) = flow.and_then(|state| state["flowId"].as_str()) {
            self.cancel_left_sign_in(&instance, Some(flow));
        }
        true
    }
}

#[cfg(test)]
mod tests;
