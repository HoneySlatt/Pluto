//! The text generators' list, wizard and pickers, against a server that answers what a test says.

use eframe::egui::{self, Key, Modifiers, Pos2, Vec2};
use egui_kittest::kittest::Queryable;
use pluto_core::text_generators::SavedKey;
use serde_json::{Value, json};

use super::dialogs::{Dialog, GONE};
use super::*;
use crate::protocol::Action;
use crate::theme;
use crate::ui::providers::testing::Client;
use crate::ui::secret_field::REDACTED;
use crate::ui::settings::{PROVIDERS_PAGE, SOURCE_CONTROL_PAGE, page_width};

const WRITE: &str = "server.updateSettings";
const KEY_TYPED: &str = "sk-Typed-1";

fn codex() -> Value {
    json!({"instanceId": "codex", "driver": "codex", "displayName": "Codex", "enabled": true,
        "installed": true, "status": "ready", "auth": {"status": "authenticated"},
        "models": [{"slug": "gpt-6", "name": "GPT-6", "isDefault": true}]})
}

fn generator(url: &str) -> Value {
    json!({"kind": "openaiCompatible", "baseUrl": url, "apiKey": REDACTED, "enabled": true})
}

/// One on, one off, and one that this version does not wholly understand.
fn settings() -> Value {
    let mut attic = generator("http://attic:1234/v1");
    attic["enabled"] = json!(false);
    attic["label"] = json!("Attic");
    json!({
        "textGenerators": {
            "openai": generator("https://api.openai.com/v1"),
            "custom": attic,
            "later": {"kind": "gemini", "baseUrl": "https://later.example/v1", "enabled": true,
                "apiKey": ""},
        },
        "textGenerationModelSelection": {"instanceId": "codex", "model": "gpt-6"},
        "sourceControlWriterModelSelection": null,
        "providerInstances": {},
        "enableProviderUpdateChecks": false,
    })
}

/// The Providers page, in a window that holds it whole.
fn page(settings: Value) -> Client {
    page_of(settings, Vec2::new(1440.0, 1800.0))
}

fn page_of(settings: Value, size: Vec2) -> Client {
    let mut client = Client::new(settings, json!([codex()]), "codex");
    client.harness.set_size(size);
    updates(&mut client, true);
    client.open_page("codex");
    client.sent();
    client
}

/// Whether the server takes `{update}` for a generator that is there.
fn updates(client: &mut Client, on: bool) {
    let app = client.harness.state_mut();
    app.state.config["environment"]["capabilities"]["textGeneratorUpdates"] = json!(on);
}

/// What was asked since the last look about the generators or the settings.
fn requests(client: &mut Client) -> Vec<(&'static str, String, Value)> {
    let sent = client.sent().into_iter().filter_map(|action| match action {
        Action::Request {
            key,
            method: method @ (LIST_MODELS | WRITE),
            payload,
        } => Some((method, key, payload)),
        _ => None,
    });
    sent.collect()
}

#[track_caller]
fn request(client: &mut Client, method: &str) -> (String, Value) {
    let mut sent = requests(client);
    assert_eq!(sent.len(), 1, "{method}: {sent:?}");
    let (sent, key, payload) = sent.remove(0);
    assert_eq!(sent, method);
    (key, payload)
}

/// The patch of the only request, a write of the settings.
#[track_caller]
fn patch(client: &mut Client) -> (String, Value) {
    let (key, mut payload) = request(client, WRITE);
    (key, payload["patch"].take())
}

fn models(names: &[&str]) -> Value {
    let model = |id: &&str| json!({"id": id, "name": id});
    json!({"models": names.iter().map(model).collect::<Vec<_>>()})
}

/// Clicks the words `label` drawn last: a dialog's come after the page's.
#[track_caller]
fn click(client: &mut Client, label: &str) {
    let texts = client.texts();
    let found = texts.iter().rfind(|(text, _)| text == label);
    let (_, rect) = found.unwrap_or_else(|| panic!("no {label:?} in {texts:#?}"));
    client.click_at(rect.center());
}

/// Replaces what the field under the label `name` holds.
#[track_caller]
fn fill(client: &mut Client, name: &str, text: &str) {
    let label = client.find(name).unwrap_or_else(|| panic!("no {name:?}"));
    client.click_at(Pos2::new(label.left() + 60.0, label.top() + 40.0));
    client.press(Modifiers::COMMAND, Key::A);
    client.press(Modifiers::NONE, Key::Backspace);
    client.paste(text);
}

fn open_menu(client: &mut Client, name: &str) {
    let label = format!("Actions for {name}");
    client.harness.get_by_label(&label).click();
    client.harness.run_steps(3);
}

fn click_switch(client: &mut Client, name: &str) {
    let row = client.find(name).expect("the generator's row");
    let main = client.harness.ctx.content_rect().width() - theme::SIDEBAR_WIDTH;
    let right = theme::SIDEBAR_WIDTH + main / 2.0 + page_width(PROVIDERS_PAGE, main) / 2.0;
    let menu = 28.0 + 8.0;
    client.click_at(Pos2::new(right - 16.0 - menu - 15.0, row.center().y + 11.0));
}

fn mentions(client: &Client, part: &str) -> bool {
    client.texts().iter().any(|(text, _)| text.contains(part))
}

fn saved(client: &Client) -> &Value {
    &client.harness.state().state.config["settings"]["textGenerators"]
}

/// The typed key is nowhere that outlives the request which carried it.
#[track_caller]
fn assert_forgotten(client: &Client) {
    let app = client.harness.state();
    assert!(!app.text_generators.holds_key(KEY_TYPED), "it is kept");
    assert!(
        !app.state.config.to_string().contains(KEY_TYPED),
        "it is in the settings"
    );
    assert!(!mentions(client, KEY_TYPED), "it is shown");
}

/// Opens the wizard on OpenAI, with a key typed.
fn typed(client: &mut Client) {
    click(client, "Add generator");
    client.paste(KEY_TYPED);
}

/// The wizard after the check of its settings: the key of the save on its way, and its patch.
fn checked(client: &mut Client, listed: &[&str]) -> (String, Value) {
    let (key, _) = request(client, LIST_MODELS);
    client.answer(&key, Ok(models(listed)));
    patch(client)
}

/// What the server answers to the save of `id`: its settings, a mark for the key.
fn with_saved(id: &str, mut entry: Value) -> Value {
    if entry["apiKey"].as_str().is_some_and(|key| !key.is_empty()) {
        entry["apiKey"] = json!(REDACTED);
    }
    let mut settings = settings();
    settings["textGenerators"][id] = entry;
    settings
}

#[test]
fn a_server_without_generators_shows_none_and_is_asked_nothing() {
    let mut settings = settings();
    settings
        .as_object_mut()
        .expect("settings")
        .remove("textGenerators");
    settings["textGenerationModelSelection"]["instanceId"] = json!("gone");
    let mut client = page(settings);
    client.assert_hides("Text generators");
    client.assert_hides("Add generator");
    client
        .harness
        .state_mut()
        .open_settings_page(SOURCE_CONTROL_PAGE);
    client.harness.run_steps(3);
    // It cannot tell whether an unknown writer is one: nothing is said of it.
    assert!(!mentions(&client, "was removed"));
    let app = client.harness.state_mut();
    app.open_menu = Some("settings-model:text-generation-model".into());
    app.settings_picker = Some(("text-generation-model".into(), Rect::ZERO));
    client.harness.run_steps(3);
    client.assert_shows("GPT-6");
    assert_eq!(requests(&mut client), []);
}

#[test]
fn the_list_names_each_generator_and_what_it_does_not_understand() {
    let mut settings = settings();
    settings["textGenerators"]["openai"]["region"] = json!("eu");
    let mut client = page(settings);
    client.assert_shows("OpenAI");
    client.assert_shows("Attic");
    client.assert_shows("Off · attic:1234/v1");
    client.assert_shows(
        "api.openai.com/v1\nThis version does not know its setting region: it stays as it is.",
    );
    client.assert_shows(
        "later.example/v1\nThis version does not know its service, gemini: it stays as it is.",
    );
    open_menu(&mut client, "later.example");
    client.assert_hides("Edit");
    client.assert_shows("Remove");
    client.press(Modifiers::NONE, Key::Escape);
    // One that is off lists no models.
    open_menu(&mut client, "Attic");
    client.assert_shows("Edit");
    client.assert_hides("Show models");

    let mut empty = settings_without_generators();
    empty["textGenerators"] = json!({});
    page(empty).assert_shows("No text generators yet");
}

fn settings_without_generators() -> Value {
    let mut settings = settings();
    settings["textGenerators"] = json!({});
    settings
}

#[test]
fn a_switch_writes_the_whole_generator_and_shows_until_it_is_answered() {
    let mut client = page(settings());
    click_switch(&mut client, "Attic");
    client.assert_shows("attic:1234/v1");
    // Another click before the answer asks nothing more.
    click_switch(&mut client, "Attic");
    let mut on = settings()["textGenerators"]["custom"].clone();
    on["enabled"] = json!(true);
    let (key, sent) = patch(&mut client);
    assert_eq!(
        sent,
        json!({"textGenerators": {"custom": {"update": on.clone()}}})
    );
    client.answer(&key, Ok(with_saved("custom", on.clone())));
    assert_eq!(saved(&client)["custom"], on);

    // Refused, it is as before and the reason is said.
    click_switch(&mut client, "OpenAI");
    client.assert_shows("Off · api.openai.com/v1");
    let (key, _) = patch(&mut client);
    client.answer(&key, Err("The disk is full.".into()));
    client.assert_shows("Couldn't turn OpenAI off");
    client.assert_shows("The disk is full.");
    client.assert_shows("api.openai.com/v1");
    assert_eq!(saved(&client)["openai"]["enabled"], true);

    // A server from before `{update}` takes the settings themselves.
    updates(&mut client, false);
    click_switch(&mut client, "OpenAI");
    let mut off = settings()["textGenerators"]["openai"].clone();
    off["enabled"] = json!(false);
    assert_eq!(
        patch(&mut client).1,
        json!({"textGenerators": {"openai": off}})
    );
}

#[test]
fn a_generator_is_checked_then_saved_and_its_key_forgotten() {
    let mut client = page(settings_without_generators());
    click(&mut client, "Add generator");
    client.assert_shows("Add a text generator");
    // Nothing leaves without a key.
    click(&mut client, "Connect");
    client.press(Modifiers::NONE, Key::Enter);
    assert_eq!(requests(&mut client), []);
    fill(&mut client, "API key", KEY_TYPED);
    assert!(!mentions(&client, KEY_TYPED), "the field is not masked");
    fill(&mut client, "Name (optional)", "Work");
    client.press(Modifiers::NONE, Key::Enter);
    client.assert_shows("Connecting");
    let config = json!({"kind": "openaiCompatible", "label": "Work", "enabled": true,
        "baseUrl": "https://api.openai.com/v1", "apiKey": KEY_TYPED});
    let (key, input) = request(&mut client, LIST_MODELS);
    assert_eq!(input, json!({"id": "openai", "config": config}));
    // Locked while it is checked: what was checked is what is saved.
    fill(&mut client, "Name (optional)", "Other");
    client.answer(&key, Ok(models(&["gpt-6-mini"])));
    let (key, sent) = patch(&mut client);
    assert_eq!(
        sent,
        json!({"textGenerators": {"openai": config}}),
        "a new one is no update"
    );
    client.answer(&key, Ok(with_saved("openai", config)));
    assert_forgotten(&client);
    assert_eq!(saved(&client)["openai"]["apiKey"], REDACTED);
    client.assert_shows(
        "Work is connected and lists 1 model. Switch any of these to it, or keep what they use now.",
    );
    client.assert_shows("Thread titles and other generated text");
    client.assert_shows("Follows the text generation model");
    // Back, the form edits the one that was added, and keeps its key.
    click(&mut client, "Back");
    client.assert_shows("Save and continue");
    click(&mut client, "Save and continue");
    let (_, input) = request(&mut client, LIST_MODELS);
    assert_eq!(input["id"], "openai");
    assert_eq!(input["config"]["apiKey"], REDACTED);
}

#[test]
fn a_new_generator_takes_an_id_that_nothing_has() {
    // A generator and an agent's instance are named by the same ids.
    let mut taken = settings();
    taken["providerInstances"]["openai-2"] = json!({"driver": "codex"});
    let mut client = page(taken);
    typed(&mut client);
    click(&mut client, "Connect");
    let (_, input) = request(&mut client, LIST_MODELS);
    assert_eq!(input["id"], "openai-3");
}

#[test]
fn a_custom_address_is_asked_for_and_another_service_gets_no_key() {
    let mut client = page(settings_without_generators());
    typed(&mut client);
    client.assert_hides("Base URL");
    click(&mut client, "Custom");
    client.assert_shows("API key (optional)");
    assert_forgotten(&client);
    // Its first field has the keyboard.
    client.paste("ftp://desk/v1");
    client.press(Modifiers::NONE, Key::Tab);
    client.assert_shows(
        "Enter an http:// or https:// address, without a name, a password or a query.",
    );
    click(&mut client, "Connect");
    assert_eq!(requests(&mut client), []);
    fill(&mut client, "Base URL", "http://localhost:11434/v1");
    click(&mut client, "Connect");
    let (_, input) = request(&mut client, LIST_MODELS);
    assert_eq!(
        input,
        json!({"id": "custom", "config": {"kind": "openaiCompatible", "apiKey": "",
            "baseUrl": "http://localhost:11434/v1", "enabled": true}})
    );
}

#[test]
fn a_refused_key_is_never_repeated() {
    let mut client = page(settings_without_generators());
    typed(&mut client);
    click(&mut client, "Connect");
    let (key, _) = request(&mut client, LIST_MODELS);
    client.answer(&key, Err(format!("Incorrect API key: {KEY_TYPED}")));
    client.assert_shows("Incorrect API key: \u{2022}\u{2022}\u{2022}");
    assert!(!mentions(&client, KEY_TYPED));
    // Nothing was saved, and the form can be sent again.
    assert_eq!(requests(&mut client), []);
    click(&mut client, "Connect");
    let (key, _) = checked(&mut client, &["a"]);
    client.answer(&key, Err(format!("Bad settings: {KEY_TYPED}")));
    client.assert_shows("Bad settings: \u{2022}\u{2022}\u{2022}");
    assert_eq!(saved(&client), &json!({}));
    // Its form closed meanwhile, a toast says the same.
    click(&mut client, "Connect");
    let (key, _) = checked(&mut client, &["a"]);
    client.press(Modifiers::NONE, Key::Escape);
    client.answer(&key, Err(format!("Worse settings: {KEY_TYPED}")));
    client.assert_shows("Couldn't save OpenAI");
    client.assert_shows("Worse settings: \u{2022}\u{2022}\u{2022}");
    assert_forgotten(&client);
}

#[test]
fn a_form_closed_before_its_check_ends_saves_nothing() {
    let mut client = page(settings_without_generators());
    typed(&mut client);
    click(&mut client, "Connect");
    let (key, _) = request(&mut client, LIST_MODELS);
    click(&mut client, "Cancel");
    assert_forgotten(&client);
    client.answer(&key, Ok(models(&["a"])));
    assert_eq!(requests(&mut client), []);
}

#[test]
fn an_edit_keeps_the_key_and_what_is_unknown() {
    let mut edited = settings();
    edited["textGenerators"]["custom"]["region"] = json!("eu");
    let entry = edited["textGenerators"]["custom"].clone();
    let mut client = page(edited);
    open_menu(&mut client, "Attic");
    click(&mut client, "Edit");
    client.assert_shows("Edit Attic");
    client.assert_shows(REDACTED);
    fill(&mut client, "Name (optional)", "Loft");
    click(&mut client, "Save and continue");
    let mut wanted = entry.clone();
    wanted["label"] = json!("Loft");
    let (key, input) = request(&mut client, LIST_MODELS);
    assert_eq!(input, json!({"id": "custom", "config": wanted}));
    // Meanwhile another client turned it on: that stays.
    let mut meanwhile = settings();
    meanwhile["textGenerators"]["custom"] = entry;
    meanwhile["textGenerators"]["custom"]["enabled"] = json!(true);
    client.settings(meanwhile);
    client.answer(&key, Ok(models(&[])));
    wanted["enabled"] = json!(true);
    assert_eq!(
        patch(&mut client).1,
        json!({"textGenerators": {"custom": {"update": wanted}}})
    );
}

#[test]
fn an_address_that_changes_says_what_becomes_of_the_key() {
    const LOSES: &str = "The server keeps a key for the address it was saved with alone: with another, it forgets this one.";
    let mut client = page(settings());
    open_menu(&mut client, "Attic");
    click(&mut client, "Edit");
    client.assert_hides(LOSES);
    fill(&mut client, "Base URL", "http://cellar:1234/v1");
    client.assert_shows(LOSES);
    client.assert_hides(REDACTED);
    fill(&mut client, "API key (optional)", KEY_TYPED);
    client.assert_hides(LOSES);
}

#[test]
fn a_typed_key_goes_where_the_form_says_though_the_generator_moved() {
    let mut client = page(settings());
    open_menu(&mut client, "Attic");
    click(&mut client, "Edit");
    let mut moved = settings();
    moved["textGenerators"]["custom"]["baseUrl"] = json!("https://elsewhere.example/v1");
    client.settings(moved);
    let shown = "http://attic:1234/v1";
    client.assert_shows(shown);
    fill(&mut client, "API key (optional)", KEY_TYPED);
    click(&mut client, "Save and continue");
    let (key, input) = request(&mut client, LIST_MODELS);
    assert_eq!(input["config"]["apiKey"], KEY_TYPED);
    assert_eq!(input["config"]["baseUrl"], shown);
    client.answer(&key, Ok(models(&[])));
    let (_, sent) = patch(&mut client);
    let sent = &sent["textGenerators"]["custom"]["update"];
    assert_eq!(sent["apiKey"], KEY_TYPED);
    assert_eq!(sent["baseUrl"], shown);
}

#[test]
fn a_reference_to_a_secret_is_named_and_kept() {
    let mut referenced = settings();
    let secret = json!({"provider": "1password", "reference": "op://vault/item/key"});
    referenced["textGenerators"]["custom"]["apiKey"] = secret.clone();
    let mut client = page(referenced);
    open_menu(&mut client, "Attic");
    click(&mut client, "Edit");
    client.assert_shows(
        "Read from a secret source, 1password. It stays as it is, and is not edited here.",
    );
    assert!(!mentions(&client, "op://"));
    fill(&mut client, "Name (optional)", "Loft");
    click(&mut client, "Save and continue");
    let (_, input) = request(&mut client, LIST_MODELS);
    assert_eq!(input["config"]["apiKey"], secret);
    assert!(matches!(
        wire::saved_key(&input["config"]),
        SavedKey::Reference(_)
    ));
}

#[test]
fn a_generator_removed_by_another_client_is_not_added_back() {
    let mut client = page(settings());
    open_menu(&mut client, "Attic");
    click(&mut client, "Edit");
    click(&mut client, "Save and continue");
    let (key, _) = request(&mut client, LIST_MODELS);
    let mut without = settings();
    let list = without["textGenerators"].as_object_mut();
    list.expect("generators").remove("custom");
    client.settings(without);
    client.assert_shows(GONE);
    client.answer(&key, Ok(models(&["a"])));
    click(&mut client, "Save and continue");
    assert_eq!(requests(&mut client), []);
    // One added since under the same id is another.
    client.settings(settings());
    client.assert_shows(GONE);
    click(&mut client, "Save and continue");
    assert_eq!(requests(&mut client), []);
}

#[test]
fn a_removal_is_confirmed_and_said() {
    let mut client = page(settings());
    open_menu(&mut client, "OpenAI");
    click(&mut client, "Remove");
    client.assert_shows("Remove OpenAI?");
    client.assert_shows(
        "This deletes the API key stored on Workshop. Anything set to use this generator falls back to the text generation model.",
    );
    click(&mut client, "Cancel");
    assert_eq!(requests(&mut client), []);
    open_menu(&mut client, "OpenAI");
    click(&mut client, "Remove");
    click(&mut client, "Remove");
    let (key, sent) = patch(&mut client);
    assert_eq!(sent, json!({"textGenerators": {"openai": null}}));
    client.assert_hides("Remove OpenAI?");
    client.assert_shows("Removing");
    client.answer(&key, Err("The disk is full.".into()));
    client.assert_shows("Couldn't remove OpenAI");
    client.assert_shows("OpenAI");
    open_menu(&mut client, "OpenAI");
    click(&mut client, "Remove");
    click(&mut client, "Remove");
    let (key, _) = patch(&mut client);
    let mut without = settings();
    let list = without["textGenerators"].as_object_mut();
    list.expect("generators").remove("openai");
    client.answer(&key, Ok(without));
    client.assert_shows("Removed OpenAI");
    client.assert_hides("OpenAI");
    // One without a key loses none.
    open_menu(&mut client, "later.example");
    click(&mut client, "Remove");
    client.assert_shows(
        "Anything set to use this generator falls back to the text generation model.",
    );
}

#[test]
fn the_models_of_a_generator_are_listed_searched_and_asked_again() {
    let mut client = page(settings());
    open_menu(&mut client, "OpenAI");
    click(&mut client, "Show models");
    client.assert_shows("OpenAI models");
    client.assert_shows("Loading the model list.");
    let (key, input) = request(&mut client, LIST_MODELS);
    assert_eq!(input, json!({"id": "openai"}));
    let mut many: Vec<Value> = (0..400)
        .map(|n| json!({"id": format!("lab/model-{n}"), "name": format!("Model {n}")}))
        .collect();
    many.push(json!({"id": "lab/last", "name": "Zeta"}));
    client.answer(&key, Ok(json!({"models": many})));
    client.assert_shows("401 models available. Pick one in a text generation model picker.");
    client.assert_shows("Model 0");
    client.assert_shows("lab/model-0");
    // Those out of sight are not laid out.
    client.assert_hides("Model 40");
    client.paste("ZETA");
    client.assert_shows("lab/last");
    client.assert_hides("Model 0");
    client.paste("?");
    client.assert_shows("No models match.");

    click(&mut client, "Refresh");
    let (key, input) = request(&mut client, LIST_MODELS);
    assert_eq!(input, json!({"id": "openai", "refresh": true}));
    client.answer(&key, Err("The service is down.".into()));
    client.assert_shows("The model list couldn't load.");
    client.assert_shows("The service is down.");
    // It is not asked again by itself.
    client.harness.run_steps(5);
    assert_eq!(requests(&mut client), []);
    click(&mut client, "Refresh");
    let (key, _) = request(&mut client, LIST_MODELS);
    client.answer(&key, Ok(json!({"models": "many"})));
    client.assert_shows("The server's answer cannot be read.");
    click(&mut client, "Done");
    client.assert_hides("OpenAI models");
}

/// Its mark is the same whatever the key is, and another key may list others.
#[test]
fn a_saved_generator_is_asked_for_its_models_again() {
    let mut client = page(settings());
    let show = |client: &mut Client| {
        open_menu(client, "OpenAI");
        click(client, "Show models");
        requests(client)
    };
    let sent = show(&mut client);
    client.answer(&sent[0].1, Ok(models(&["old"])));
    click(&mut client, "Done");
    assert_eq!(show(&mut client), [], "they are known");
    click(&mut client, "Done");
    open_menu(&mut client, "OpenAI");
    click(&mut client, "Edit");
    fill(&mut client, "API key (optional)", KEY_TYPED);
    click(&mut client, "Save and continue");
    let (key, _) = checked(&mut client, &["new"]);
    client.answer(&key, Ok(settings()));
    click(&mut client, "Done");
    assert_eq!(show(&mut client).len(), 1);
}

/// Opens the second step of the wizard, on the generator `openai`.
fn second_step(settings: Value) -> Client {
    let mut client = page(settings.clone());
    open_menu(&mut client, "OpenAI");
    click(&mut client, "Edit");
    click(&mut client, "Save and continue");
    let (key, _) = checked(&mut client, &["gpt-6-mini", "gpt-6-nano"]);
    client.answer(&key, Ok(settings));
    client
}

/// Opens the picker of the wizard's first task, whose button says `model`.
#[track_caller]
fn open_first_task(client: &mut Client, model: &str) {
    let task = client.find("Thread titles and other generated text");
    let line = task.expect("the first task").center().y;
    let texts = client.texts();
    let on_line =
        |(text, rect): &&(String, Rect)| text == model && (rect.center().y - line).abs() < 6.0;
    let button = texts.iter().rfind(on_line).expect("its model").1;
    client.click_at(button.center());
}

#[test]
fn the_wizard_s_picker_opens_on_the_new_generator_when_what_writes_offers_nothing() {
    let mut signed_out = codex();
    signed_out["status"] = json!("error");
    signed_out["auth"]["status"] = json!("unauthenticated");
    let mut empty = codex();
    empty["models"] = json!([]);
    for (writer, label) in [(signed_out, "GPT-6"), (empty, "gpt-6")] {
        let mut client = second_step(settings());
        client.providers(json!([writer]));
        client.sent();
        open_first_task(&mut client, label);
        let sent = requests(&mut client);
        client.answer(&sent[0].1, Ok(models(&["gpt-6-mini", "gpt-6-nano"])));
        let shown = client.harness.state().picker_provider.as_deref();
        assert_eq!(shown, Some("openai"));
        client.assert_shows("gpt-6-nano");
    }
    // One that is off offers nothing either: the picker stays on what writes now.
    let mut off = settings();
    off["textGenerators"]["openai"]["enabled"] = json!(false);
    let mut client = second_step(off);
    let mut signed_out = codex();
    signed_out["status"] = json!("error");
    client.providers(json!([signed_out]));
    open_first_task(&mut client, "GPT-6");
    let shown = client.harness.state().picker_provider.as_deref();
    assert_eq!(shown, Some("codex"));
}

#[test]
fn a_task_takes_a_generator_s_model_and_tests_it() {
    let mut client = second_step(settings());
    client.assert_shows(
        "OpenAI is connected and lists 2 models. Switch any of these to it, or keep what they use now.",
    );
    // Only a generator answers for little: an agent would start a session.
    client.assert_hides("Test");
    open_first_task(&mut client, "GPT-6");
    let shown = client.harness.state().picker_provider.as_deref();
    assert_eq!(shown, Some("codex"), "it opens on what writes now");
    let sent = requests(&mut client);
    assert_eq!(sent[0].2, json!({"id": "openai"}));
    client.answer(&sent[0].1, Ok(models(&["gpt-6-mini", "gpt-6-nano"])));
    let app = client.harness.state_mut();
    assert_eq!(app.providers().len(), 1, "the stand-ins stay in the picker");
    app.picker_provider = Some("openai".into());
    client.harness.run_steps(2);
    click(&mut client, "gpt-6-nano");
    let (key, sent) = patch(&mut client);
    let chosen = json!({"instanceId": "openai", "model": "gpt-6-nano"});
    assert_eq!(sent, json!({"textGenerationModelSelection": chosen}));
    let mut after = settings();
    after["textGenerationModelSelection"] = chosen;
    client.answer(&key, Ok(after.clone()));

    client.assert_shows("Test");
    let test = client.find("Test").expect("the first task's button");
    client.click_at(test.center());
    let (key, input) = request(&mut client, LIST_MODELS);
    assert_eq!(
        input,
        json!({"id": "openai", "test": true, "model": "gpt-6-nano"})
    );
    // One at a time.
    client.click_at(test.center());
    assert_eq!(requests(&mut client), []);
    client.answer(&key, Ok(models(&[])));
    client.assert_shows("gpt-6-nano answered. It works.");
    client.click_at(test.center());
    let (key, _) = request(&mut client, LIST_MODELS);
    client.answer(&key, Err("The model does not exist.".into()));
    client.assert_shows("The model does not exist.");
    // It says nothing of the model chosen since.
    after["textGenerationModelSelection"]["model"] = json!("gpt-6-mini");
    client.settings(after);
    client.assert_hides("The model does not exist.");
}

#[test]
fn a_choice_that_cannot_write_says_so_and_what_writes_instead() {
    let mut chosen = settings();
    chosen["textGenerationModelSelection"] = json!({"instanceId": "custom", "model": "llama"});
    chosen["sourceControlWriterModelSelection"] = json!({"instanceId": "openai-9", "model": "x"});
    let mut client = second_step(chosen.clone());
    client.assert_shows("Attic is off: a coding agent writes these instead.");
    client.assert_shows(
        "What ran this model was removed: the text generation model is used instead.",
    );
    client.press(Modifiers::NONE, Key::Escape);

    let app = client.harness.state_mut();
    app.open_settings_page(SOURCE_CONTROL_PAGE);
    client.harness.run_steps(4);
    client.assert_shows(
        "What ran this model was removed: the text generation model is used instead.",
    );
    // General is a long page.
    client.harness.set_size(Vec2::new(1440.0, 6000.0));
    client.harness.state_mut().open_settings_page(0);
    client.harness.run_steps(4);
    client.assert_shows("Attic is off: a coding agent writes these instead.");

    // The picker lists neither: it opens on the first that can write.
    let app = client.harness.state_mut();
    app.open_settings_page(SOURCE_CONTROL_PAGE);
    client.harness.run_steps(3);
    client.sent();
    click(&mut client, "x");
    assert_eq!(
        client.harness.state().picker_provider.as_deref(),
        Some("codex")
    );
    client.assert_shows("GPT-6");
    let offered = client.harness.state().writers(&ModelSelection {
        instance_id: "openai-9".into(),
        model: "x".into(),
        options: None,
    });
    let ids: Vec<&str> = offered
        .iter()
        .filter_map(|p| p["instanceId"].as_str())
        .collect();
    assert_eq!(ids, ["codex", "openai", "later"]);
}

#[test]
fn the_picker_asks_each_generator_once_and_again_after_a_failure() {
    let mut client = page(settings());
    client
        .harness
        .state_mut()
        .open_settings_page(SOURCE_CONTROL_PAGE);
    client.harness.run_steps(3);
    client.sent();
    let open = |client: &mut Client| {
        let app = client.harness.state_mut();
        app.open_menu = Some("settings-model:source-control-writer-model".into());
        let anchor = Rect::from_min_size(Pos2::new(700.0, 300.0), Vec2::new(100.0, 28.0));
        app.settings_picker = Some(("source-control-writer-model".into(), anchor));
        client.harness.run_steps(3);
    };
    open(&mut client);
    let sent = requests(&mut client);
    let ids: Vec<&Value> = sent.iter().map(|(_, _, input)| &input["id"]).collect();
    assert_eq!(ids, ["openai", "later"], "the one that is off is not asked");
    client.answer(&sent[0].1, Ok(models(&["gpt-6-mini"])));
    client.answer(&sent[1].1, Err("Unknown service.".into()));
    assert_eq!(requests(&mut client), [], "a failure is not asked again");
    client.press(Modifiers::NONE, Key::Escape);
    open(&mut client);
    let sent = requests(&mut client);
    let ids: Vec<&Value> = sent.iter().map(|(_, _, input)| &input["id"]).collect();
    assert_eq!(ids, ["later"], "the next opening asks what failed alone");
    // The settings closed, the next visit asks all again.
    client.press(Modifiers::NONE, Key::Escape);
    client.harness.state_mut().settings_page = None;
    client.harness.run_steps(2);
    assert!(client.harness.state().text_generators.lists.is_empty());
}

#[test]
fn a_lost_connection_ends_what_was_on_its_way() {
    let mut client = page(settings());
    click_switch(&mut client, "OpenAI");
    typed(&mut client);
    click(&mut client, "Connect");
    let sent = requests(&mut client);
    client.disconnect();
    assert_forgotten(&client);
    let app = client.harness.state();
    assert!(app.text_generators.jobs.is_empty());
    assert_eq!(app.toasts.titles(), ["Couldn't turn OpenAI off"]);
    assert_eq!(saved(&client)["openai"]["enabled"], true);
    client.reconnect();
    client.assert_shows(LOST);
    // An answer that comes all the same changes nothing.
    for (_, key, _) in sent {
        client.answer(&key, Ok(models(&["a"])));
    }
    assert_eq!(requests(&mut client), []);
}

#[test]
fn another_server_gets_nothing_of_the_last_one() {
    let mut client = page(settings());
    typed(&mut client);
    click(&mut client, "Connect");
    let (key, _) = request(&mut client, LIST_MODELS);
    client.change_server();
    let state = &client.harness.state().text_generators;
    assert!(state.dialog.is_none() && state.lists.is_empty() && state.jobs.is_empty());
    client.answer(&key, Ok(models(&["a"])));
    assert_eq!(requests(&mut client), []);
    assert_forgotten(&client);
    // No number serves twice.
    let sent = client.harness.state().text_generators.sent;
    assert!(sent >= 2, "{sent}");
}

#[test]
fn leaving_the_page_closes_the_form_and_a_toast_says_the_end() {
    let mut client = page(settings_without_generators());
    typed(&mut client);
    client
        .harness
        .state_mut()
        .open_settings_page(SOURCE_CONTROL_PAGE);
    client.harness.run_steps(2);
    assert_forgotten(&client);
    assert!(client.harness.state().text_generators.dialog.is_none());

    client.open_page("codex");
    typed(&mut client);
    click(&mut client, "Connect");
    let (key, sent) = checked(&mut client, &["a"]);
    client.harness.state_mut().settings_page = None;
    client.harness.run_steps(2);
    let entry = sent["textGenerators"]["openai"].clone();
    client.answer(&key, Ok(with_saved("openai", entry)));
    assert_eq!(client.harness.state().toasts.titles(), ["Added OpenAI"]);
    assert_forgotten(&client);
}

#[test]
fn a_save_carries_the_switch_before_it() {
    let mut client = page(settings());
    click_switch(&mut client, "OpenAI");
    let (switch, _) = patch(&mut client);
    open_menu(&mut client, "OpenAI");
    click(&mut client, "Edit");
    click(&mut client, "Save and continue");
    let (_, sent) = checked(&mut client, &["a"]);
    assert_eq!(sent["textGenerators"]["openai"]["update"]["enabled"], false);
    assert!(!switch.is_empty());
}

#[test]
fn a_typed_key_cannot_be_undone_to() {
    let mut client = page(settings_without_generators());
    click(&mut client, "Add generator");
    client.paste(KEY_TYPED);
    client.harness.run_steps(12);
    client.press(Modifiers::COMMAND, Key::A);
    client.press(Modifiers::NONE, Key::Backspace);
    client.press(Modifiers::COMMAND, Key::Z);
    assert_forgotten(&client);
}

/// The pictures of the page and its dialogs, for whoever wants to look at them.
#[test]
fn the_page_and_its_dialogs_are_drawn_at_every_width() {
    let folder = std::env::var("PLUTO_GENERATORS_SNAPSHOT_DIR").ok();
    for width in [360.0, 720.0, 1440.0] {
        let save = |client: &mut Client, name: &str| {
            assert!(!mentions(client, "widget ID"), "{:?}", client.texts());
            let Some(folder) = &folder else {
                return;
            };
            // The hover of the last click.
            client.harness.event(egui::Event::PointerGone);
            client.harness.run_steps(2);
            let picture = client.harness.render().expect("the picture");
            let file = std::path::Path::new(folder).join(format!("{name}-{width}.png"));
            picture.save(file).expect("the file");
        };
        // The page stands beside the sidebar.
        let window = width + theme::SIDEBAR_WIDTH;
        let open = |settings: Value, height: f32| {
            let mut client = Client::new(settings, json!([codex()]), "codex");
            client.harness.set_size(Vec2::new(window, height));
            updates(&mut client, true);
            client.open_page("codex");
            client.sent();
            client
        };
        let mut whole = settings();
        whole["idleCompaction"] = json!("onReturn");
        whole["backgroundCompactionEnabled"] = json!(false);
        // The editor of an agent is long in a narrow page.
        let height = if width < 500.0 { 6000.0 } else { 2000.0 };
        let mut client = open(whole, height);
        client.assert_shows("Text generators");
        client.assert_shows("Advanced");
        save(&mut client, "page");

        // A dialog stands over the whole window.
        let window = |client: &mut Client| {
            client.harness.set_size(Vec2::new(width, 900.0));
            client.harness.run_steps(4);
        };
        client.harness.state_mut().open_generator_form(None);
        window(&mut client);
        client.assert_shows("Service");
        save(&mut client, "connect");
        click(&mut client, "Custom");
        client.paste("ftp://desk/v1");
        client.press(Modifiers::NONE, Key::Tab);
        save(&mut client, "custom");
        client.press(Modifiers::NONE, Key::Escape);

        client
            .harness
            .state_mut()
            .open_generator_form(Some("openai"));
        client.harness.run_steps(3);
        click(&mut client, "Save and continue");
        let (key, _) = checked(&mut client, &["gpt-6-mini"]);
        let mut chosen = settings();
        chosen["textGenerationModelSelection"] =
            json!({"instanceId": "openai", "model": "gpt-6-mini-with-a-long-name-2026-12-01"});
        chosen["sourceControlWriterModelSelection"] =
            json!({"instanceId": "custom", "model": "llama"});
        client.answer(&key, Ok(chosen.clone()));
        client.settings(chosen);
        save(&mut client, "use-it");
        client.press(Modifiers::NONE, Key::Escape);

        client.harness.state_mut().open_generator_models("openai");
        client.harness.run_steps(2);
        let (key, _) = request(&mut client, LIST_MODELS);
        let many: Vec<Value> = (0..40)
            .map(|n| json!({"id": format!("lab/model-{n}"), "name": format!("Model {n}")}))
            .collect();
        client.answer(&key, Ok(json!({"models": many})));
        save(&mut client, "models");
        client.press(Modifiers::NONE, Key::Escape);
        client.harness.state_mut().ask_to_remove_generator("openai");
        client.harness.run_steps(3);
        save(&mut client, "remove");
        assert!(matches!(
            client.harness.state().text_generators.dialog,
            Some(Dialog::Remove(_))
        ));
    }
}
