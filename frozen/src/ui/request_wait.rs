//! What asks the owner something takes no press before it was there to be read.
//!
//! A request may come under the pointer, or take the keyboard, at any moment: the one before it was
//! answered here or on the phone, another thread opened, the list was reordered. The second click
//! of a double click, or a key still held, would then answer what nobody read. So a request waits
//! from the moment it takes its place on screen: its buttons, its menu and its keys do nothing
//! until [`WAIT`] has passed and what was pressed meanwhile is let go. A press made before that is
//! dropped, not kept. What else comes or changes by itself, as a notice or a toast, waits too when
//! its button sends, gives an access or writes a setting.
//!
//! [`takes_presses`] is the rule, for every request of the client; the phone has its own
//! (`RequestWait.kt`). What waits is drawn [`faded`], and still has the pointer and the keyboard:
//! the press falls on nothing behind it, and the keyboard stays where it was.

use eframe::egui::{self, Event, Id, Key, Response, Ui};
use pluto_core::{agent_requests, secret_requests};

use crate::app::App;
use crate::model::TurnItem;
use crate::ui::composer::Mode;
use crate::ui::widgets;

/// How long a request is there before it takes a press, in seconds: longer than the two clicks of a
/// double click are apart, and too short to be in the way of who reads (ADR-0125).
pub(crate) const WAIT: f64 = 0.6;

/// The opacity of what is disabled.
const FADED: f32 = 0.64;

/// The request that stands in a place.
#[derive(Clone, Copy)]
struct Standing {
    what: Id,
    since: f64,
    /// The last frame that showed it: after one without it, it comes again.
    shown: u64,
    ready: bool,
}

/// Whether `what`, which asks something in `place`, takes a press in this frame. Called in each
/// frame that shows it, before its keys are read. It asks for the one frame that ends the wait.
///
/// `what` tells it from any other request that may stand there, by what there is to read in it.
/// Where it is drawn, and how, is not part of it: it waits once.
pub(crate) fn takes_presses(
    ctx: &egui::Context,
    place: impl egui::AsId,
    what: impl egui::AsId,
) -> bool {
    let id = Id::new(place).with("request-wait");
    let what = Id::new(what);
    let frame = ctx.cumulative_frame_nr();
    let now = ctx.input(|i| i.time);
    let known = ctx.data(|data| data.get_temp::<Standing>(id));
    let known = known.filter(|known| known.what == what && known.shown + 1 >= frame);
    if let Some(known) = known.filter(|known| known.shown == frame) {
        // The keys of this frame may be taken by now.
        return known.ready;
    }
    let (since, mut ready) = known.map_or((now, false), |known| (known.since, known.ready));
    if !ready {
        let left = since + WAIT - now;
        if left > 0.0 {
            widgets::draw_again_in(ctx, left as f32);
        } else {
            let (pressed, held) = ctx.input(|i| (is_pressed(i), is_held(i)));
            ready = !pressed && !held;
            if pressed && !held {
                ctx.request_repaint();
            }
        }
    }
    let standing = Standing {
        what,
        since,
        shown: frame,
        ready,
    };
    ctx.data_mut(|data| data.insert_temp(id, standing));
    ready
}

/// Whether the pointer or a key that answers is down. Letting go of it draws a frame.
fn is_held(input: &egui::InputState) -> bool {
    input.pointer.any_down() || input.key_down(Key::Enter) || input.key_down(Key::Space)
}

/// Whether something was pressed or let go in this frame, which was drawn as waiting until then.
fn is_pressed(input: &egui::InputState) -> bool {
    let mut events = input.events.iter();
    input.pointer.any_pressed()
        || input.pointer.any_released()
        || events.any(|event| matches!(event, Event::Key { .. }))
}

/// Draws a part of a request with `add`, faded as long as the request is not `ready`.
pub(crate) fn faded<R>(ui: &mut Ui, ready: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let opacity = ui.opacity();
    if !ready {
        ui.set_opacity(opacity * FADED);
    }
    let added = add(ui);
    ui.set_opacity(opacity);
    added
}

/// Draws a button of a request with `add`. Whether it is clicked, once the request is `ready`.
pub(crate) fn button(ui: &mut Ui, ready: bool, add: impl FnOnce(&mut Ui) -> Response) -> bool {
    let response = faded(ui, ready, add);
    tell_ready(&response, ready);
    response.clicked() && ready
}

/// Tells a screen reader that the control drawn at `response`, once it has its name, is disabled
/// until it is `ready`.
pub(crate) fn tell_ready(response: &Response, ready: bool) {
    if !ready {
        let disabled = |node: &mut egui::accesskit::Node| node.set_disabled();
        response.ctx.accesskit_node_builder(response.id, disabled);
    }
}

/// Which requests of the thread being drawn take a press in this frame.
#[derive(Default)]
pub(crate) struct Ready {
    /// What has the composer, and moves the rest of the thread as it ends.
    pub request: Option<Id>,
    /// The approval, the question or the plan that has the composer.
    pub composer: bool,
    /// The approvals that a message would decline, those behind the one shown too.
    pub message: bool,
    /// The cards of the timeline: secrets, what else an agent or an app asks, and the sign-ins that
    /// can be refused. They move together, so they wait together.
    pub cards: bool,
}

impl App {
    /// Tells which requests of the thread about to be drawn take a press in this frame.
    pub(crate) fn settle_requests(&mut self, ctx: &egui::Context, mode: &Mode) {
        self.requests_ready = self.requests_ready(ctx, mode);
    }

    fn requests_ready(&self, ctx: &egui::Context, mode: &Mode) -> Ready {
        let mut ready = Ready {
            request: None,
            composer: true,
            message: true,
            cards: true,
        };
        let Some(detail) = self.current_detail() else {
            return ready;
        };
        let panel = self.in_panel();
        let thread = self.draft_scope(detail.id());
        let composer = match mode {
            Mode::Normal => None,
            Mode::Approval(approval, _) => Some(Id::new(approval)),
            Mode::Question(input) => {
                let question = input.questions.get(self.question_index);
                Some(Id::new((&input.request_id, self.question_index, question)))
            }
            Mode::Plan(plan) => Some(Id::new((&plan.id, &plan.plan_markdown))),
        };
        ready.request = composer;
        if composer.is_some() {
            let place = ("composer-request", panel);
            ready.composer = takes_presses(ctx, place, (&thread, composer));
        }
        if matches!(mode, Mode::Approval(..)) {
            let approvals = self.shown_approvals();
            let ids: Vec<_> = approvals.iter().map(|a| &a.request_id).collect();
            let place = ("message-over-approvals", panel);
            ready.message = takes_presses(ctx, place, (&thread, ids));
        }

        // What there is to read in each one, not when its row was written: the server may write one
        // again as it was.
        let in_rows = |item: &TurnItem| {
            let secret = item.kind == "secret_request" && item.thread_id == detail.id();
            if secret && secret_requests::is_pending(item) {
                return Some(Id::new(&item.data));
            }
            let asked = self.mcp_apps.asked(&item.id);
            asked.or_else(|| self.sign_in_refusable(item))
        };
        let rows = detail.visible.iter().map(|row| &row.item);
        let rows = rows.filter_map(|item| Some((&item.id, in_rows(item)?)));
        let under = detail.turn_items.iter();
        let under = under.filter(|item| agent_requests::waits_in(item, detail.id()));
        let under = under.map(|item| (&item.id, Id::new(agent_requests::card(item))));
        let cards: Vec<_> = rows.chain(under).collect();
        if !cards.is_empty() {
            // The end of the composer's request moves them too.
            let place = ("timeline-requests", panel);
            ready.cards = takes_presses(ctx, place, (&thread, composer, cards));
        }
        ready
    }
}
