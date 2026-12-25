//! Sends the changes made to a provider instance (`usePersistEnvironmentProviderInstanceMutation`).
//!
//! A change is shown at once. What the server last told of the instance is kept until it answers:
//! a change that it refuses is taken back, and its reason said. A secret does not go to the
//! settings this client holds: they get the mark that the server puts in the place of one it
//! keeps, and the page asks [`App::secret_control`] whether the server has it yet.
use std::collections::BTreeMap;

use eframe::egui;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{InstanceRow, driver_secrets};
use crate::app::App;
use crate::ui::secret_field::REDACTED;
use crate::ui::settings::Control;
use crate::ui::toasts::{Kind, Toast};

const REFUSED: &str = "Could not update provider instance";
const LOST: &str =
    "The connection dropped before the server answered. Check the provider once it is back.";

/// By the id of the instance.
#[derive(Default)]
pub(crate) struct ProviderSaves(BTreeMap<String, Unsaved>);

/// An instance whose changes are on their way.
struct Unsaved {
    /// The instance as the server last told it, null for none.
    told: Value,
    /// The instance as the changes make it, null for none.
    shown: Value,
    /// The secrets on their way. A change made meanwhile carries them too: the mark of a secret
    /// that the server then refuses would tell it to keep one that it does not have.
    secrets: Secrets,
    /// The answers that have not come yet.
    awaited: usize,
}

/// By the variable or the configuration key that holds it.
type Secrets = BTreeMap<String, Zeroizing<String>>;

impl App {
    /// One instance's `create`, `upsert` or `remove`, applied here at once and sent as
    /// `server.updateSettings`' `providerInstanceMutation`.
    pub(crate) fn mutate_provider_instance(&mut self, mut mutation: Value) {
        let id = mutation["instanceId"].as_str().unwrap_or_default();
        let id = id.to_owned();
        let told = self.told_instance(&id);
        let unsaved = self.provider_saves.0.entry(id.clone());
        let unsaved = unsaved.or_insert_with(|| Unsaved {
            told,
            shown: Value::Null,
            secrets: Secrets::new(),
            awaited: 0,
        });
        unsaved.awaited += 1;
        if let Some(instance) = mutation.get_mut("instance") {
            put_secrets(instance, &unsaved.secrets);
        }
        let mut shown = mutation["instance"].clone();
        unsaved.secrets = take_secrets(&mut shown);
        unsaved.shown = shown.clone();
        self.show_instance(&id, shown);
        self.send_request(
            format!("settings:providerInstances:{id}"),
            "server.updateSettings",
            json!({"patch": {}, "providerInstanceMutation": mutation}),
        );
    }

    /// The server answered a change of the instance `id`, with its settings when it took it.
    pub(crate) fn provider_instance_saved(&mut self, id: &str, result: Result<Value, String>) {
        if let Some(unsaved) = self.provider_saves.0.get_mut(id) {
            unsaved.awaited -= 1;
            // The last change holds the ones before it.
            if unsaved.awaited == 0
                && let Some(unsaved) = self.provider_saves.0.remove(id)
            {
                match &result {
                    // What it told since is as new, or newer.
                    Ok(settings) if self.told_instance(id) == unsaved.shown => {
                        if let Some(instances) = settings["providerInstances"].as_object() {
                            let saved = instances.get(id).cloned();
                            self.show_instance(id, saved.unwrap_or_default());
                        }
                    }
                    Ok(_) => {}
                    Err(_) => self.show_instance(id, unsaved.told),
                }
            }
        }
        if !self.provider_saves.0.contains_key(id) {
            self.acp_instance_saved(id, result.is_ok());
        }
        match result.err() {
            // Its answer says why itself.
            error if self.usage.answering.contains_key(id) => self.usage_access_saved(id, error),
            Some(error) => {
                let toast = Toast::new(Kind::Error, REFUSED).description(error);
                self.toasts.add(toast);
            }
            None => {}
        }
    }

    /// The server told its settings: those of an instance it says nothing new of stay as they
    /// were changed here.
    pub(crate) fn provider_settings_told(&mut self) {
        for (id, mut unsaved) in std::mem::take(&mut self.provider_saves.0) {
            let told = self.told_instance(&id);
            if told == unsaved.told {
                self.show_instance(&id, unsaved.shown.clone());
            } else {
                unsaved.told = told;
            }
            self.provider_saves.0.insert(id, unsaved);
        }
    }

    /// The connection dropped: nothing tells whether the changes on their way arrived, until the
    /// server gives its settings again.
    pub(crate) fn provider_saves_lost(&mut self) {
        self.acp_agents_lost();
        self.sign_ins_lost();
        let lost = std::mem::take(&mut self.provider_saves.0);
        if lost.is_empty() {
            return;
        }
        for (id, unsaved) in lost {
            self.usage.answering.remove(&id);
            self.show_instance(&id, unsaved.told);
        }
        self.toasts.notice(Kind::Warning, LOST.into());
    }

    /// Forgets what is typed for a provider once its field is no longer drawn, or the connection
    /// dropped: after the rest of the frame.
    pub(crate) fn settle_provider_page(&mut self, ctx: &egui::Context) {
        let connected = self.connected();
        self.settle_provider_sign_in(ctx);
        self.settle_provider_install();
        self.settle_acp_agents();
        self.settle_text_generators();
        self.secret_fields.settle(ctx, connected);
        self.env_drafts
            .retain(|instance, draft| draft.settle(ctx, instance, connected));
    }

    /// The client goes to another server: what the page follows on this one ends while it can still
    /// be told.
    pub(crate) fn leave_provider_page(&mut self) {
        if let Some(ctx) = self.egui_ctx.clone() {
            self.leave_provider_sign_in(&ctx);
        }
        self.leave_provider_install();
        self.acp_agents_lost();
        self.sign_ins_lost();
    }

    /// The field of a secret of `row`, which `is_set` finds in an instance: it shows as saved once
    /// the server has it.
    pub(super) fn secret_control(
        &self,
        row: &InstanceRow,
        placeholder: &str,
        is_set: impl Fn(&Value) -> bool,
    ) -> Control {
        let set = is_set(&row.instance);
        let unsaved = self.provider_saves.0.get(&row.id);
        let saved = set && unsaved.is_none_or(|unsaved| is_set(&unsaved.told));
        let placeholder = if set && !saved { SAVING } else { placeholder };
        Control::Secret {
            saved,
            placeholder: placeholder.to_owned(),
            width: super::FIELD_WIDTH,
        }
    }

    /// Whether the secret of the variable `name` of `instance` is still on its way to a server
    /// that has none.
    pub(super) fn is_saving_variable(&self, instance: &str, name: &str) -> bool {
        self.provider_saves.0.get(instance).is_some_and(|unsaved| {
            let mut told = unsaved.told["environment"].as_array().into_iter().flatten();
            unsaved.secrets.contains_key(name)
                && !told
                    .any(|variable| variable["name"] == name && variable["valueRedacted"] == true)
        })
    }

    /// The entry of the instance `id` in the settings, null for none.
    fn told_instance(&self, id: &str) -> Value {
        self.state.config["settings"]["providerInstances"][id].clone()
    }

    /// Writes the entry of the instance `id` in the settings held here, without one when it is
    /// null: replaced whole, as a merge would keep what was removed until the server's echo.
    fn show_instance(&mut self, id: &str, instance: Value) {
        let mut instances = self.provider_instances_map();
        if instance.is_null() {
            instances.remove(id);
        } else {
            instances.insert(id.to_owned(), instance);
        }
        let settings = &mut self.state.config["settings"];
        if !settings.is_object() {
            *settings = json!({});
        }
        settings["providerInstances"] = Value::Object(instances);
    }
}

/// What a secret's field says while the server has not answered.
pub(super) const SAVING: &str = "Saving\u{2026}";

/// Does to `target` what turned `before` into `after`; a list is one value.
pub(super) fn apply_changes(target: &mut Value, before: &Value, after: &Value) {
    let (Some(fields), Some(old), Some(new)) = (
        target.as_object_mut(),
        before.as_object(),
        after.as_object(),
    ) else {
        *target = after.clone();
        return;
    };
    for key in old.keys().filter(|key| !new.contains_key(*key)) {
        fields.remove(key);
    }
    for (key, value) in new {
        let old = old.get(key).unwrap_or(&Value::Null);
        if old != value {
            apply_changes(fields.entry(key).or_insert(Value::Null), old, value);
        }
    }
}

/// Takes the secrets out of `instance`, and leaves the server's mark for each.
fn take_secrets(instance: &mut Value) -> Secrets {
    let mut taken = Secrets::new();
    for variable in variables_mut(instance) {
        let value = variable["value"].as_str().unwrap_or_default();
        if variable["sensitive"] == true && !value.is_empty() {
            let name = variable["name"].as_str().unwrap_or_default();
            taken.insert(name.to_owned(), Zeroizing::new(value.to_owned()));
            variable["value"] = "".into();
            variable["valueRedacted"] = true.into();
        } else if variable["valueRedacted"] == false
            && let Some(variable) = variable.as_object_mut()
        {
            // The server does not tell it either.
            variable.remove("valueRedacted");
        }
    }
    for (key, value) in driver_secrets_mut(instance) {
        if let Some(secret) = value.as_str().filter(|s| !s.is_empty() && *s != REDACTED) {
            taken.insert(key, Zeroizing::new(secret.to_owned()));
            *value = REDACTED.into();
        }
    }
    taken
}

/// Puts `secrets` back where `instance` has the server's mark for them.
fn put_secrets(instance: &mut Value, secrets: &Secrets) {
    for variable in variables_mut(instance) {
        let name = variable["name"].as_str().unwrap_or_default();
        if variable["valueRedacted"] == true
            && let Some(secret) = secrets.get(name)
        {
            variable["value"] = json!(secret.as_str());
            variable["valueRedacted"] = false.into();
        }
    }
    for (key, value) in driver_secrets_mut(instance) {
        if let Some(secret) = secrets.get(&key).filter(|_| *value == REDACTED) {
            *value = json!(secret.as_str());
        }
    }
}

fn variables_mut(instance: &mut Value) -> impl Iterator<Item = &mut Value> {
    let variables = instance.get_mut("environment");
    variables
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
}

/// The secrets that the driver of `instance` keeps in its configuration (`driver_secrets`), those
/// that are there.
fn driver_secrets_mut(instance: &mut Value) -> impl Iterator<Item = (String, &mut Value)> {
    let secrets = driver_secrets(instance["driver"].as_str().unwrap_or_default());
    let config = instance.get_mut("config").and_then(Value::as_object_mut);
    config
        .into_iter()
        .flatten()
        .filter(move |(key, _)| secrets.iter().any(|(secret, ..)| secret == key))
        .map(|(key, value)| (format!("config.{key}"), value))
}
