//! What an instance needs before it runs (`setup` in `ProviderSettingsPanel.tsx` and
//! `ProviderInstanceCard.tsx`): the provider's sign-in, and for Grok Build the API key that
//! replaces it, an environment variable with a field of its own.
use eframe::egui::{Pos2, Rect, Shape, Stroke, Ui, Vec2};
use serde_json::{Value, json};

use super::environment::{
    dedicated_variable, is_dedicated, is_reference, remove_button, variables,
};
use super::{InstanceRow, card_shape, section_title};
use crate::app::App;
use crate::ui::settings::{Control, Row, RowAction, control_middle, row_divider, row_height};

/// The room kept at the right of the key's field for the button that removes the key, which
/// stands where those of the variables below do.
const REMOVE: f32 = 26.0;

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
        let account = live
            .filter(|_| can_authenticate == Some(true) && !keeps_accounts(row))
            .filter(|live| self.follow_provider_sign_in(ui.ctx(), &row.id, live));
        if account.is_none() && key.is_none() {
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
        if let Some(live) = account {
            bottom = self.provider_account(ui, row, live, inside.min, inside.width());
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
            let divided = bottom > inside.top();
            if divided {
                let line = Stroke::new(1.0, row_divider());
                ui.painter().hline(inside.x_range(), bottom, line);
            }
            let place = Pos2::new(inside.left(), bottom);
            bottom = self.provider_api_key(ui, row, name, place, inside.width(), divided);
        }
        let card = Rect::from_min_max(
            Pos2::new(min.x, top),
            Pos2::new(min.x + width, bottom + 1.0),
        );
        ui.painter().set(backdrop, card_shape(card));
        card.bottom() + 24.0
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

/// Codex in T3's managed mode keeps a list of ChatGPT accounts, whose sign-in comes back to T3's
/// own page (`CodexSetupSection.tsx`): not a sign-in this client can offer.
fn keeps_accounts(row: &InstanceRow) -> bool {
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
