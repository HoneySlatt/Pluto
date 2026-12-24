//! The instance's environment variables (`ProviderEnvironmentSection` in
//! `components/settings/ProviderInstanceCard.tsx`).
//!
//! The server never returns sensitive values: it sends an empty value with
//! `valueRedacted`, shown as "Stored secret, enter a new value to replace".
//! A value typed here lives in the draft until it is sent, or until its row,
//! its page or the connection is gone. Values are never logged.
//!
//! A variable is sent back as it came but for what was changed in its row,
//! what this client does not know of it included: a reference to a secret of
//! another store, a field of a later server.

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::saving::SAVING;
use super::{InstanceRow, paint_card};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::secret_field::forget_undo;
use crate::ui::settings::{Control, Row, RowAction};
use crate::ui::widgets;

/// `EnvironmentDraftRow`: a variable, what was changed of it, and the text
/// being typed in each field (`DraftInput` commits on Enter or blur).
struct EnvRow {
    key: u64,
    /// The variable as the server told it or was last sent it, null for a new one.
    stored: Value,
    name: String,
    /// The value typed in place of the stored one.
    value: Option<Zeroizing<String>>,
    sensitive: bool,
    name_edit: String,
    value_edit: Zeroizing<String>,
}

impl EnvRow {
    /// `makeEnvironmentDraftRow`; null makes a new one, sensitive until it is told otherwise.
    fn new(key: u64, stored: Value) -> Self {
        let name = stored["name"].as_str().unwrap_or_default();
        Self {
            key,
            name: name.to_owned(),
            value: None,
            sensitive: is_sensitive(&stored),
            name_edit: name.to_owned(),
            value_edit: Zeroizing::new(shown_value(&stored).to_owned()),
            stored,
        }
    }

    /// The variable to send: the stored one, with what was changed.
    fn variable(&self) -> Value {
        let mut variable = if self.stored.is_object() || !self.is_changed() {
            self.stored.clone()
        } else {
            json!({"value": "", "sensitive": self.sensitive})
        };
        if self.name != self.stored["name"].as_str().unwrap_or_default() {
            variable["name"] = json!(self.name);
        }
        if let Some(value) = &self.value {
            variable["value"] = json!(value.as_str());
            variable["valueRedacted"] = false.into();
            if let Some(variable) = variable.as_object_mut() {
                variable.remove("secret");
            }
        }
        if self.sensitive != is_sensitive(&self.stored) {
            variable["sensitive"] = json!(self.sensitive);
            if !self.sensitive {
                variable["valueRedacted"] = false.into();
            }
        }
        variable
    }

    fn is_changed(&self) -> bool {
        self.name != self.stored["name"].as_str().unwrap_or_default()
            || self.value.is_some()
            || self.sensitive != is_sensitive(&self.stored)
    }

    /// A new row where nothing is entered yet.
    fn is_blank(&self) -> bool {
        self.stored.is_null() && !self.is_changed()
    }

    /// Drops the value typed, and what egui keeps of its field to undo.
    fn forget_value(&mut self, ctx: &egui::Context, instance: &str) {
        self.value = None;
        self.value_edit = Zeroizing::new(shown_value(&self.stored).to_owned());
        forget_undo(ctx, field_id(instance, self.key, VALUE));
    }
}

/// The draft rows of one instance and what they were derived from.
#[derive(Default)]
pub(crate) struct EnvDraft {
    rows: Vec<EnvRow>,
    /// The environment the rows are of: last told or last sent.
    source: Value,
    next_key: u64,
    /// The rows were drawn since the last `settle`.
    drawn: bool,
}

impl EnvDraft {
    /// Shows `environment`, which came from elsewhere.
    fn reset(&mut self, ctx: &egui::Context, instance: &str, environment: Value) {
        for row in &mut self.rows {
            row.forget_value(ctx, instance);
        }
        self.rows.clear();
        for variable in environment.as_array().into_iter().flatten() {
            self.add(variable.clone());
        }
        self.source = environment;
    }

    fn add(&mut self, stored: Value) {
        self.next_key += 1;
        self.rows.push(EnvRow::new(self.next_key, stored));
    }

    /// The rows were sent, and `environment` is what the settings hold of them: their secrets
    /// are only marked there.
    fn sent(&mut self, ctx: &egui::Context, instance: &str, environment: Value) {
        let kept = environment.as_array().map_or(&[][..], Vec::as_slice);
        let rows = self.rows.iter_mut().filter(|row| !row.is_blank());
        let rows: Vec<&mut EnvRow> = rows.collect();
        if rows.len() != kept.len() {
            // One of them has a field of its own now.
            return self.reset(ctx, instance, environment);
        }
        for (row, stored) in rows.into_iter().zip(kept) {
            row.stored = stored.clone();
            if is_sensitive(stored) {
                row.forget_value(ctx, instance);
            }
            row.value = None;
        }
        self.source = environment;
    }

    /// Forgets what is typed, after the rest of the frame: all of it once the rows are no longer
    /// drawn, the secrets once the connection dropped. False when nothing is left to keep.
    pub(super) fn settle(&mut self, ctx: &egui::Context, instance: &str, connected: bool) -> bool {
        let drawn = std::mem::take(&mut self.drawn);
        for row in &mut self.rows {
            if !drawn || (!connected && row.sensitive) {
                row.forget_value(ctx, instance);
            }
        }
        drawn
    }

    #[cfg(test)]
    pub(super) fn holds(&self, text: &str) -> bool {
        self.rows.iter().any(|row| {
            row.value_edit.contains(text) || row.value.as_ref().is_some_and(|v| v.contains(text))
        })
    }
}

/// Whether `variable` is a secret; a new one is.
fn is_sensitive(variable: &Value) -> bool {
    variable.is_null() || variable["sensitive"] == true
}

/// Whether the value of `variable` is a reference to a secret of another store: beside an empty
/// value on the wire, or in its place.
pub(super) fn is_reference(variable: &Value) -> bool {
    variable["secret"].is_object() || variable["value"].is_object()
}

/// The value of `variable` that its field starts from.
fn shown_value(variable: &Value) -> &str {
    let shown = variable["valueRedacted"] != true && !is_reference(variable);
    let value = variable["value"].as_str().filter(|_| shown);
    value.unwrap_or_default()
}

/// `ENVIRONMENT_VARIABLE_NAME_PATTERN`: `^[a-zA-Z_][a-zA-Z0-9_]*$`.
fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `publishRows`: None while a row is half filled with an invalid name; blank
/// new rows are skipped, and a name that the server gave is its own to judge.
fn published(rows: &[EnvRow]) -> Option<Vec<Value>> {
    let filled = rows.iter().filter(|row| !row.is_blank());
    filled
        .map(|row| (!row.is_changed() || valid_name(&row.name)).then(|| row.variable()))
        .collect()
}

const ROW_STEP: f32 = 36.0;

/// Where the parts of a variable are, from the corner of its row.
struct VariableLayout {
    name: Rect,
    equals: Pos2,
    value: Rect,
    lock: Rect,
    remove: Rect,
    height: f32,
}

impl VariableLayout {
    /// The name is this wide at most, and at least so for the value to stand beside it.
    const NAME_MAX: f32 = 176.0;
    const NAME_MIN: f32 = 120.0;

    /// In a row `room` wide, with a sign `equals` wide.
    fn of(room: f32, equals: f32) -> Self {
        let field = |from: f32, to: f32, line: f32| {
            Rect::from_min_max(Pos2::new(from, line), Pos2::new(to, line + 28.0))
        };
        let icon = |right: f32, line: f32| {
            Rect::from_min_size(Pos2::new(right - 20.0, line + 4.0), Vec2::splat(20.0))
        };
        let remove = icon(room, 0.0);
        // The name and the value share what the sign, the lock and the cross leave.
        let shared = room - (6.0 + equals + 6.0) - 2.0 * (6.0 + 20.0);
        if shared / 2.0 < Self::NAME_MIN {
            let lock = icon(room, ROW_STEP);
            return Self {
                name: field(0.0, remove.left() - 6.0, 0.0),
                equals: Pos2::new(0.0, ROW_STEP + 6.0),
                value: field(equals + 6.0, lock.left() - 6.0, ROW_STEP),
                lock,
                remove,
                height: 2.0 * ROW_STEP,
            };
        }
        let name = field(0.0, (shared / 2.0).min(Self::NAME_MAX), 0.0);
        let lock = icon(remove.left() - 6.0, 0.0);
        Self {
            name,
            equals: Pos2::new(name.right() + 6.0, 6.0),
            value: field(name.right() + 6.0 + equals + 6.0, lock.left() - 6.0, 0.0),
            lock,
            remove,
            height: ROW_STEP,
        }
    }
}

impl App {
    /// The Variables card, without the one that has a field of its own
    /// ([`dedicated_variable`]); returns its height.
    pub(super) fn provider_environment(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        left: f32,
        top: f32,
        width: f32,
    ) -> f32 {
        // As it is after the field above, which this frame's click may have left.
        let latest = self.saved_instance(&row.id).unwrap_or_default();
        let (dedicated, listed) = split_variables(&row.driver, &latest);
        let mut draft = self.env_drafts.remove(&row.id).unwrap_or_default();
        draft.drawn = true;
        // The echo of what was sent is what the rows are of already.
        if draft.source != listed {
            draft.reset(ui.ctx(), &row.id, listed);
        }
        let count = draft.rows.len();
        let locked = |row: &EnvRow| row.stored["valueRedacted"] == true;
        let footer = if draft.rows.iter().any(locked) {
            "Sensitive values are stored separately and never returned to the app. To rename a \
             saved one or make it plain text, remove it and add it again."
        } else {
            "Sensitive values are stored separately and never returned to the app."
        };
        let small = font(12.0, Weight::Regular);
        let muted = theme::muted_foreground();
        let footer = widgets::galley(ui, footer, small, muted, 16.0, width - 34.0);

        let header = Row {
            id: format!("provider:{}:variables", row.id),
            title: "Variables".into(),
            description: "API keys, base URLs, and other per-instance CLI settings.".into(),
            status: None,
            layers: false,
            reset: false,
            control: Control::OutlineIcon {
                label: "Add variable",
                icon: "plus",
                icon_size: 12.0,
            },
        };
        let header_height = self.rows_height(ui, std::slice::from_ref(&header), width);
        let equals = widgets::text_width(ui, "=", font(12.0, Weight::Regular));
        let places = VariableLayout::of(width - 34.0, equals);
        let height = if count == 0 {
            header_height
        } else {
            header_height + count as f32 * places.height + footer.size().y + 12.0
        };
        let card = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, height));
        paint_card(ui, card);
        let header_rect = Rect::from_min_size(
            Pos2::new(card.left() + 1.0, card.top() + 1.0),
            Vec2::new(width - 2.0, header_height - 1.0),
        );
        let add = matches!(
            self.settings_row(ui, header_rect, &header, false),
            Some(RowAction::Click)
        );

        // Without the server there is nowhere to send what would be typed.
        let connected = self.connected();
        let mut changed = false;
        let mut remove: Option<usize> = None;
        let inner_left = card.left() + 17.0;
        let mut y = card.top() + header_height - 1.0;
        for (index, variable) in draft.rows.iter_mut().enumerate() {
            let corner = Vec2::new(inner_left, y);
            let locked = locked(variable);
            if field(
                ui,
                places.name.translate(corner),
                field_id(&row.id, variable.key, NAME),
                &mut variable.name_edit,
                ("Name of the variable", "VARIABLE_NAME"),
                false,
                connected && !locked,
            ) {
                let name = variable.name_edit.trim().to_owned();
                changed |= name != variable.name;
                variable.name_edit = name.clone();
                variable.name = name;
            }
            widgets::text(
                ui,
                places.equals + corner,
                "=",
                font(12.0, Weight::Regular),
                theme::muted_foreground(),
                16.0,
            );
            let value = &variable.stored["value"];
            let placeholder = if locked && self.is_saving_variable(&row.id, &variable.name) {
                SAVING
            } else if locked {
                "Stored secret, enter a new value to replace"
            } else if is_reference(&variable.stored) {
                "Kept in another secret store, enter a new value to replace"
            } else if value.is_null() || value.is_string() {
                "value"
            } else {
                "Unknown value, enter a new one to replace it"
            };
            if field(
                ui,
                places.value.translate(corner),
                field_id(&row.id, variable.key, VALUE),
                &mut variable.value_edit,
                (&format!("Value of {}", variable.name), placeholder),
                variable.sensitive,
                connected,
            ) {
                // A field left as it was changes nothing: an empty one is no new secret.
                let before = variable.value.as_ref().map(|value| value.as_str());
                if before.unwrap_or(shown_value(&variable.stored)) != variable.value_edit.as_str() {
                    let typed = Some(variable.value_edit.clone());
                    variable.value =
                        typed.filter(|value| value.as_str() != shown_value(&variable.stored));
                    changed = true;
                }
            }
            let tooltip = if variable.sensitive {
                "Sensitive, stored separately"
            } else {
                "Plain text"
            };
            let icon = if variable.sensitive {
                "lock"
            } else {
                "lock-open"
            };
            // A reference is always one to a secret.
            if !is_reference(&variable.stored) {
                let lock = places.lock.translate(corner);
                let mut place = ui.new_child(egui::UiBuilder::new().max_rect(lock));
                if locked || !connected {
                    place.disable();
                }
                let id = ("env-lock", &row.id, variable.key);
                if widgets::icon_button(&mut place, lock, id, icon, 12.0, muted, tooltip).clicked()
                {
                    variable.sensitive = !variable.sensitive;
                    changed = true;
                }
            }
            let remove_name = format!("Remove {}", variable.name);
            let remove_place = places.remove.translate(corner);
            if remove_button(ui, remove_place, (&row.id, variable.key), &remove_name) {
                remove = Some(index);
            }
            y += places.height;
        }
        if count > 0 {
            ui.painter().galley(Pos2::new(inner_left, y), footer, muted);
        }
        if let Some(index) = remove {
            draft.rows.remove(index).forget_value(ui.ctx(), &row.id);
            changed = true;
        }
        if add {
            // `addVariable`: a sensitive blank row, published once named.
            draft.add(Value::Null);
        }
        if changed && let Some(listed) = published(&draft.rows) {
            // `updateGenericEnvironment`: the variable of the field above
            // stays, unless the list now gives it itself.
            let retyped = listed.iter().any(|v| is_dedicated(&row.driver, v));
            let kept = dedicated.into_iter().filter(|_| !retyped);
            self.save_environment(row, kept.chain(listed).collect());
            let saved = self.saved_instance(&row.id).unwrap_or_default();
            let (_, listed) = split_variables(&row.driver, &saved);
            draft.sent(ui.ctx(), &row.id, listed);
        }
        self.env_drafts.insert(row.id.clone(), draft);
        height
    }

    /// `updateEnvironment`: the variables, or no key at all without any.
    pub(super) fn save_environment(&mut self, row: &InstanceRow, variables: Vec<Value>) {
        let mut instance = row.instance.clone();
        if let Some(object) = instance.as_object_mut() {
            if variables.is_empty() {
                object.remove("environment");
            } else {
                object.insert("environment".into(), Value::Array(variables));
            }
        }
        self.save_instance(row, instance);
    }
}

/// The variables of `instance`, as the server holds them.
pub(super) fn variables(instance: &Value) -> Vec<Value> {
    let variables = instance["environment"].as_array();
    variables.cloned().unwrap_or_default()
}

/// The variables of `instance` that have a field of their own, and the list of the others.
fn split_variables(driver: &str, instance: &Value) -> (Vec<Value>, Value) {
    let (dedicated, listed): (Vec<Value>, Vec<Value>) = variables(instance)
        .into_iter()
        .partition(|variable| is_dedicated(driver, variable));
    (dedicated, Value::Array(listed))
}

/// The variable a driver has a field of its own for (`environmentFields` of
/// T3's client definitions), in the Setup section instead of the list here.
pub(super) fn dedicated_variable(driver: &str) -> Option<&'static str> {
    (driver == "cursor").then_some("CURSOR_API_KEY")
}

pub(super) fn is_dedicated(driver: &str, variable: &Value) -> bool {
    dedicated_variable(driver).is_some_and(|name| variable["name"] == name)
}

/// The two fields of a row.
const NAME: &str = "name";
const VALUE: &str = "value";

fn field_id(instance: &str, row: u64, what: &str) -> egui::Id {
    egui::Id::new(("provider-env", instance, row, what))
}

/// A mono `Input size="sm"`, with its name and its placeholder, that commits on Enter or blur;
/// masked when `password`. Whether its text is committed.
fn field(
    ui: &mut Ui,
    rect: Rect,
    id: egui::Id,
    text: &mut String,
    (name, placeholder): (&str, &str),
    password: bool,
    enabled: bool,
) -> bool {
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        theme::control_surface(),
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top() + 1.0),
        Pos2::new(rect.right() - 10.0, rect.bottom() - 1.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    let response = child.add_enabled(
        enabled,
        egui::TextEdit::singleline(text)
            .id(id)
            .password(password)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(theme::mono(14.0))
            .text_color(theme::foreground())
            .vertical_align(egui::Align::Center)
            .desired_width(inner.width())
            .min_size(Vec2::new(0.0, inner.height())),
    );
    widgets::name_field(&response, name);
    let commits = enabled && response.lost_focus();
    if text.is_empty() {
        widgets::placeholder(ui, response, inner, placeholder, theme::mono(14.0));
    }
    commits
}

/// `Button size="icon-micro" variant="ghost-destructive"` with an X, called `name`.
pub(super) fn remove_button(
    ui: &Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    name: &str,
) -> bool {
    let response = ui.interact(rect, ui.id().with(("env-remove", id)), Sense::click());
    widgets::name_button(&response, name);
    let color = if response.hovered() {
        let destructive = Color32::from_rgb(251, 65, 74);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::alpha(destructive, 0.1));
        destructive
    } else {
        theme::muted_foreground()
    };
    theme::paint_icon(
        ui,
        "x",
        Rect::from_center_size(rect.center(), Vec2::splat(12.0)),
        12.0,
        color,
    );
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row where `name` and `value` were typed over `stored`.
    fn row(stored: Value, name: &str, value: &str) -> EnvRow {
        let mut row = EnvRow::new(0, stored);
        row.name = name.into();
        row.value = (!value.is_empty()).then(|| Zeroizing::new(value.into()));
        row
    }

    #[test]
    fn publishing_follows_upstream() {
        assert!(
            valid_name("_FOO1") && !valid_name("1FOO") && !valid_name("A-B") && !valid_name("")
        );
        // A blank new row is skipped; a half-filled invalid one holds everything back.
        let foo = json!({"name": "FOO", "value": "bar", "sensitive": false});
        let rows = [
            EnvRow::new(0, foo.clone()),
            EnvRow::new(1, Value::Null),
            row(Value::Null, "NEW", ""),
        ];
        let new = json!({"name": "NEW", "value": "", "sensitive": true});
        assert_eq!(published(&rows), Some(vec![foo.clone(), new]));
        assert_eq!(published(&[row(Value::Null, "", "x")]), None);
        assert_eq!(published(&[row(foo.clone(), "", "")]), None);
        assert_eq!(published(&[row(foo.clone(), "1FOO", "")]), None);
        let key = json!({"name": "KEY", "value": "", "sensitive": true, "valueRedacted": true});
        assert_eq!(
            published(&[EnvRow::new(0, key.clone())]),
            Some(vec![key.clone()])
        );
        let typed = json!({"name": "KEY", "value": "x", "sensitive": true,
            "valueRedacted": false});
        assert_eq!(published(&[row(key, "KEY", "x")]), Some(vec![typed]));
        // Made secret, its value is what it was; made plain, it says that it is not hidden.
        let mut secret = EnvRow::new(0, foo.clone());
        secret.sensitive = true;
        let sent = json!({"name": "FOO", "value": "bar", "sensitive": true});
        assert_eq!(published(&[secret]), Some(vec![sent]));
        let mut plain = row(Value::Null, "FOO", "bar");
        plain.sensitive = false;
        let sent = json!({"name": "FOO", "value": "bar", "sensitive": false,
            "valueRedacted": false});
        assert_eq!(published(&[plain]), Some(vec![sent]));
    }
}
