//! What an instance needs before it runs (`setup` in `ProviderSettingsPanel.tsx` and
//! `ProviderInstanceCard.tsx`): its program, the provider's sign-in, and for Grok Build the API key
//! that replaces it, an environment variable with a field of its own.
use eframe::egui::{Pos2, Rect, Shape, Stroke, Ui, Vec2};
use pluto_core::provider_setup::AddressToOpen;
use serde_json::{Value, json};

use super::add_instance::{Kind, dialog_button_enabled};
use super::environment::{
    dedicated_variable, is_dedicated, is_reference, remove_button, variables,
};
use super::sign_in::accounts::TITLE;
use super::sign_in::{BUTTON, GAP, PAD, SIGN_OUT_COMMAND, button_width, paragraph};
use super::{InstanceRow, acp_agents, card_shape, install, section_title};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::settings::{
    Control, Flow, Row, RowAction, control_middle, row_divider, row_height, split,
};
use crate::ui::widgets;

/// The room kept at the right of the key's field for the button that removes the key, which
/// stands where those of the variables below do.
const REMOVE: f32 = 26.0;

/// A button of a row of the section, and what it does.
pub(super) struct Offer<A> {
    pub act: A,
    label: String,
    kind: Kind,
    pub enabled: bool,
}

impl<A> Offer<A> {
    pub fn new(act: A, label: impl Into<String>, kind: Kind, enabled: bool) -> Self {
        Self {
            act,
            label: label.into(),
            kind,
            enabled,
        }
    }
}

/// A row of the section from `min`: its title, its text, and its buttons beside them, or under them
/// where there is no room. Returns its bottom and what was pressed.
pub(super) fn setup_row<A: Clone>(
    ui: &mut Ui,
    title: &str,
    text: &str,
    offers: &[Offer<A>],
    min: Pos2,
    width: f32,
) -> (f32, Option<A>) {
    let sizes: Vec<f32> = offers
        .iter()
        .map(|offer| button_width(ui, &offer.label))
        .collect();
    let controls = sizes.iter().sum::<f32>() + GAP * sizes.len().saturating_sub(1) as f32;
    let shared = split(width - 2.0 * PAD.x, controls);
    let at = min + PAD;
    let title_font = font(14.0, Weight::Medium);
    widgets::text(ui, at, title, title_font, theme::foreground(), 20.0);
    let faint = theme::alpha(theme::muted_foreground(), 0.8);
    let text_top = at.y + 24.0;
    let height = paragraph(ui, text, faint, Pos2::new(at.x, text_top), shared.text);
    let text_bottom = text_top + height;

    let right = min.x + width - PAD.x;
    let start = if shared.under {
        Pos2::new(at.x, text_bottom + 8.0)
    } else {
        let middle = (at.y + text_bottom) / 2.0;
        Pos2::new(right - controls, (middle - BUTTON / 2.0).round())
    };
    let mut flow = Flow::new(start, right, BUTTON + GAP);
    let mut act = None;
    ui.push_id(("provider-setup-row", title), |ui| {
        for (offer, size) in offers.iter().zip(&sizes) {
            let rect = Rect::from_min_size(flow.place(*size, GAP), Vec2::new(*size, BUTTON));
            if dialog_button_enabled(ui, rect, &offer.label, None, offer.kind, offer.enabled) {
                act = Some(offer.act.clone());
            }
        }
    });
    let bottom = if offers.is_empty() {
        text_bottom
    } else {
        text_bottom.max(flow.top() + BUTTON)
    };
    (bottom + PAD.y, act)
}

impl App {
    /// The Setup section at `min`; returns where the next one starts, `min.y` when the instance
    /// has nothing to set up here.
    pub(super) fn provider_setup(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        live: Option<&Value>,
        min: Pos2,
        width: f32,
    ) -> f32 {
        let key = dedicated_variable(&row.driver);
        let can_authenticate = live.and_then(|p| p["setup"]["canAuthenticate"].as_bool());
        let signs_in =
            can_authenticate == Some(true) || self.provider_sign_in.runs_program(&row.id);
        let account = live
            .filter(|_| signs_in)
            .filter(|live| self.follow_provider_sign_in(ui.ctx(), &row.id, live));
        // The server is still preparing an instance that was just added.
        let preparing = keeps_accounts(row) && !signs_in && row.instance["enabled"] != false;
        let program = live.filter(|live| self.follow_provider_install(row, live));
        let address = live.map(|live| &live["auth"]["action"]);
        let address = address.filter(|action| action.is_object());
        let nothing = account.is_none() && key.is_none() && program.is_none() && address.is_none();
        if nothing && !preparing {
            return min.y;
        }
        section_title(ui, min + Vec2::new(16.0, 0.0), "Setup");
        let top = min.y + 38.0;
        // Painted last, under the content, whose height decides it.
        let backdrop = ui.painter().add(Shape::Noop);
        let inside = Rect::from_min_size(
            Pos2::new(min.x + 1.0, top + 1.0),
            Vec2::new(width - 2.0, 0.0),
        );
        let mut bottom = inside.top();
        if let Some(live) = program {
            bottom = self.provider_runtime(ui, row, live, inside.min, inside.width());
        }
        if let Some(action) = address {
            let place = divided(ui, inside, bottom);
            let address = AddressToOpen::read(action);
            bottom = self.acp_address(ui, row, address.as_ref(), place, inside.width());
        }
        if let Some(live) = account {
            let place = divided(ui, inside, bottom);
            bottom = self.provider_account(ui, row, live, place, inside.width());
        } else if preparing {
            let place = divided(ui, inside, bottom);
            let words = "Preparing sign-in.";
            bottom = setup_row::<()>(ui, TITLE, words, &[], place, inside.width()).0;
        } else if let (Some(name), Some(false)) = (key, can_authenticate) {
            let used = Row {
                id: format!("provider:{}:account", row.id),
                title: "Grok Build account".into(),
                description: format!(
                    "Using {name}. Remove it from this provider's environment to use browser sign-in."
                ),
                status: None,
                layers: false,
                reset: false,
                control: Control::None,
            };
            let height = row_height(ui, &used, width) - 1.0;
            let place = Rect::from_min_size(inside.min, Vec2::new(inside.width(), height));
            self.settings_row(ui, place, &used, false);
            bottom = place.bottom();
        }
        if let Some(name) = key {
            let place = divided(ui, inside, bottom);
            let under = place.y > inside.top();
            bottom = self.provider_api_key(ui, row, name, place, inside.width(), under);
        }
        let card = Rect::from_min_max(
            Pos2::new(min.x, top),
            Pos2::new(min.x + width, bottom + 1.0),
        );
        ui.painter().set(backdrop, card_shape(card));
        card.bottom() + 24.0
    }

    /// Does what the user confirmed for a provider, when `command` is that.
    pub(crate) fn provider_act_confirmed(&mut self, command: &Value) -> bool {
        let instance = command["instanceId"].as_str().unwrap_or_default();
        match command["type"].as_str() {
            Some(SIGN_OUT_COMMAND) => self.provider_sign_out(instance),
            Some(install::REMOVE_COMMAND) => self.remove_provider_runtime(instance),
            Some(acp_agents::DELETE_COMMAND) => self.delete_instance_confirmed(instance),
            _ => return false,
        }
        true
    }

    /// `ProviderEnvironmentFieldRow`: the key is sent once typed, and only its presence comes
    /// back. Returns the row's bottom.
    fn provider_api_key(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        name: &str,
        min: Pos2,
        width: f32,
        divided: bool,
    ) -> f32 {
        let mut variables = variables(&row.instance);
        let at = variables
            .iter()
            .position(|variable| is_dedicated(&row.driver, variable));
        let field = Row {
            id: format!("provider:{}:{name}", row.id),
            title: "Grok Build API key".into(),
            description: "Optional. Overrides browser sign-in for this provider.".into(),
            status: None,
            layers: false,
            reset: false,
            control: self.secret_control(row, "Paste API key", |instance| {
                let variables = instance["environment"].as_array().into_iter().flatten();
                let mut keys = variables.filter(|variable| is_dedicated(&row.driver, variable));
                keys.next().is_some_and(is_set)
            }),
        };
        let room = if at.is_some() { REMOVE } else { 0.0 };
        let height = row_height(ui, &field, width + 2.0 - room);
        let place = Rect::from_min_size(min, Vec2::new(width - room, height));
        // Before the field, which the click leaves: what is typed there is removed as well.
        let middle = control_middle(ui, &field, place);
        let button = Rect::from_center_size(Pos2::new(place.right(), middle), Vec2::splat(20.0));
        let removed =
            at.filter(|_| remove_button(ui, button, (&row.id, name), "Remove the API key"));
        if let Some(at) = removed {
            self.secret_fields.take(&field.id, ui.ctx());
            variables.remove(at);
            self.save_environment(row, variables);
            self.settings_row(ui, place, &field, divided);
        } else if let Some(RowAction::Text(value)) = self.settings_row(ui, place, &field, divided) {
            let typed = json!({"name": name, "value": value, "sensitive": true});
            match at {
                Some(at) => variables[at] = typed,
                None => variables.push(typed),
            }
            self.save_environment(row, variables);
        }
        place.bottom()
    }
}

/// Where the next row of the card `inside` starts, under a line when it is not the first.
fn divided(ui: &Ui, inside: Rect, bottom: f32) -> Pos2 {
    if bottom > inside.top() {
        let line = Stroke::new(1.0, row_divider());
        ui.painter().hline(inside.x_range(), bottom, line);
    }
    Pos2::new(inside.left(), bottom)
}

/// Whether the server runs a Codex of its own for `row`, and keeps its ChatGPT accounts
/// (`sign_in::accounts`): `setupMode` in `CodexSetupSection.tsx`.
pub(super) fn keeps_accounts(row: &InstanceRow) -> bool {
    row.driver == "codex" && row.instance["config"]["setupMode"] == "managed"
}

/// Whether the server holds a value for `variable`, which it never sends when sensitive; it may
/// also be a reference to another store's secret.
fn is_set(variable: &Value) -> bool {
    variable["valueRedacted"] == true
        || is_reference(variable)
        || match &variable["value"] {
            Value::String(value) => !value.is_empty(),
            value => !value.is_null(),
        }
}
