//! The add and edit form of a text generator (the first step of T3's `TextGeneratorWizard`): its
//! fields, what stops a save, and the settings it writes.
//!
//! A save changes only what the user changed, over the settings as they are at that moment: what
//! this version does not know stays, and so does another client's change to another field. A typed
//! key lives in the draft and in the requests alone, zeroed with the draft; nothing here prints it,
//! and it goes to no other address than the one the form shows.

use serde_json::{Map, Value, json};
use url::Url;
use zeroize::Zeroizing;

use super::{Brand, PRESETS, Preset, SavedKey, brand, name, saved_key, text};

/// `TextGeneratorBaseUrl`'s length, in UTF-16 units as the server counts it.
const ADDRESS_MAX: usize = 2048;

/// What stops a save.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    AddressMissing,
    AddressInvalid,
    /// The services that the form offers by name answer nobody without one.
    KeyMissing,
}

#[derive(Clone)]
pub struct Draft {
    /// The settings that the form was read from; none for a new generator.
    opened: Option<Value>,
    /// The service of a new one, by its place in `PRESETS`.
    service: usize,
    pub base_url: String,
    pub label: String,
    /// As typed; empty keeps the saved one.
    pub key: Zeroizing<String>,
}

impl Draft {
    /// The form of a new generator, on the first service.
    pub fn new() -> Self {
        Self {
            opened: None,
            service: 0,
            base_url: PRESETS[0].base_url.into(),
            label: String::new(),
            key: Zeroizing::default(),
        }
    }

    /// The form of a generator's settings.
    pub fn of(entry: &Value) -> Self {
        Self {
            opened: Some(entry.clone()),
            service: 0,
            base_url: text(entry, "baseUrl").to_owned(),
            label: text(entry, "label").to_owned(),
            key: Zeroizing::default(),
        }
    }

    pub fn is_new(&self) -> bool {
        self.opened.is_none()
    }

    pub fn service(&self) -> &'static Preset {
        &PRESETS[self.service]
    }

    /// Chooses the service of a new generator, by its place in `PRESETS`. What was typed for
    /// another goes, its key above all: it is not this one's.
    pub fn choose(&mut self, service: usize) {
        if service != self.service && service < PRESETS.len() {
            self.service = service;
            self.base_url = PRESETS[service].base_url.into();
            self.key = Zeroizing::default();
        }
    }

    fn is_custom(&self) -> bool {
        self.service().base_url.is_empty()
    }

    /// `showBaseUrl`: the services offered by name know their address.
    pub fn asks_address(&self) -> bool {
        match &self.opened {
            None => self.is_custom(),
            Some(entry) => matches!(brand(entry), Brand::Ollama | Brand::Other),
        }
    }

    /// `keyRequired`.
    pub fn needs_key(&self) -> bool {
        self.is_new() && !self.is_custom()
    }

    /// The key that the settings hold already.
    pub fn saved_key(&self) -> SavedKey {
        self.opened.as_ref().map_or(SavedKey::None, saved_key)
    }

    /// Whether the server forgets the saved key at this save: it goes only to the address it was
    /// saved for (`withoutRedirectedSecrets`), and no other was typed.
    pub fn loses_key(&self) -> bool {
        let Some(entry) = &self.opened else {
            return false;
        };
        let saved = matches!(saved_key(entry), SavedKey::Kept | SavedKey::Reference(_));
        saved && self.typed_key().is_none() && {
            let same = destination(text(entry, "baseUrl")) == destination(self.base_url.trim());
            !same
        }
    }

    fn typed_key(&self) -> Option<&str> {
        Some(self.key.trim()).filter(|key| !key.is_empty())
    }

    /// What the generator is called while its form is open.
    pub fn name(&self) -> String {
        match &self.opened {
            Some(entry) => name("", entry),
            None => self.service().label.to_owned(),
        }
    }

    pub fn problem(&self) -> Option<Problem> {
        let address = self.base_url.trim();
        if address.is_empty() {
            return Some(Problem::AddressMissing);
        }
        if !is_base_url(address) {
            return Some(Problem::AddressInvalid);
        }
        (self.needs_key() && self.typed_key().is_none()).then_some(Problem::KeyMissing)
    }

    /// The settings this form writes, over `latest`, what they are now for one that is edited.
    pub fn config(&self, latest: Option<&Value>) -> Value {
        let (address, label) = (self.base_url.trim(), self.label.trim());
        let mut config = match (&self.opened, latest.and_then(Value::as_object)) {
            (Some(_), Some(latest)) => latest.clone(),
            (Some(opened), None) => opened.as_object().cloned().unwrap_or_default(),
            (None, _) => Map::from_iter([
                ("kind".to_owned(), json!(self.service().kind)),
                ("apiKey".to_owned(), json!("")),
                ("enabled".to_owned(), json!(true)),
            ]),
        };
        let was = |field: &str| self.opened.as_ref().map(|opened| text(opened, field));
        // A typed key goes to the address that the form shows, wherever another client has moved
        // the generator meanwhile.
        if was("baseUrl") != Some(address) || self.typed_key().is_some() {
            config.insert("baseUrl".into(), json!(address));
        }
        if was("label").unwrap_or_default() != label {
            if label.is_empty() {
                config.remove("label");
            } else {
                config.insert("label".into(), json!(label));
            }
        }
        if let Some(key) = self.typed_key() {
            config.insert("apiKey".into(), json!(key));
        }
        Value::Object(config)
    }

    /// `message` without the key typed here: a service may quote the one it refuses.
    pub fn without_key(&self, message: &str) -> String {
        let Some(key) = self.typed_key() else {
            return message.to_owned();
        };
        // As it is, and as JSON writes it.
        let quoted = Zeroizing::new(Value::from(key).to_string());
        let escaped = &quoted[1..quoted.len() - 1];
        let dots = "\u{2022}\u{2022}\u{2022}";
        message.replace(escaped, dots).replace(key, dots)
    }
}

impl Default for Draft {
    fn default() -> Self {
        Self::new()
    }
}

/// `TextGeneratorBaseUrl`: an http(s) address with neither name, password, query nor fragment.
fn is_base_url(address: &str) -> bool {
    let empty = |part: Option<&str>| part.unwrap_or_default().is_empty();
    address.encode_utf16().count() <= ADDRESS_MAX
        && Url::parse(address).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && empty(url.password())
                && empty(url.query())
                && empty(url.fragment())
        })
}

/// `destination`: where an address leads, whatever slashes end it.
fn destination(address: &str) -> String {
    match Url::parse(address) {
        Ok(mut url) => {
            let path = url.path().trim_end_matches('/').to_owned();
            url.set_path(&path);
            url.into()
        }
        Err(_) => address.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEPT: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

    fn saved() -> Value {
        json!({"kind": "openaiCompatible", "label": "Desk", "baseUrl": "http://desk:1234/v1",
            "apiKey": KEPT, "enabled": false, "region": "eu"})
    }

    fn with_key(mut draft: Draft, key: &str) -> Draft {
        draft.key = Zeroizing::new(key.into());
        draft
    }

    #[test]
    fn a_new_generator_of_a_known_service_needs_its_key_alone() {
        let draft = Draft::new();
        assert!(!draft.asks_address());
        assert_eq!(draft.problem(), Some(Problem::KeyMissing));
        assert_eq!(
            with_key(Draft::new(), "  ").problem(),
            Some(Problem::KeyMissing)
        );
        let mut draft = with_key(draft, " sk-1 ");
        assert_eq!(draft.problem(), None);
        assert_eq!(
            draft.config(None),
            json!({"kind": "openaiCompatible", "baseUrl": "https://api.openai.com/v1",
                "apiKey": "sk-1", "enabled": true})
        );
        draft.label = " Work ".into();
        assert_eq!(draft.config(None)["label"], "Work");
        // Another service does not get the key typed for this one.
        draft.choose(2);
        assert!(draft.key.is_empty());
        assert_eq!(draft.config(None)["kind"], "anthropic");
        assert_eq!(
            draft.config(None)["baseUrl"],
            "https://api.anthropic.com/v1"
        );
        // One that does not exist is not chosen.
        draft.choose(9);
        assert_eq!(draft.service().id, "anthropic");
    }

    #[test]
    fn a_server_of_one_s_own_needs_an_address_and_no_key() {
        let mut draft = Draft::new();
        draft.choose(3);
        assert!(draft.asks_address() && !draft.needs_key());
        assert_eq!(draft.problem(), Some(Problem::AddressMissing));
        for address in [
            "localhost:11434/v1",
            "ftp://desk/v1",
            "http://user@desk/v1",
            "http://user:word@desk/v1",
            "http://desk/v1?key=1",
            "http://desk/v1#top",
            "http://",
            &format!("http://desk/{}", "a".repeat(2048)),
        ] {
            draft.base_url = address.into();
            assert_eq!(draft.problem(), Some(Problem::AddressInvalid), "{address}");
        }
        for address in [" http://localhost:11434/v1 ", "https://desk/v1?"] {
            draft.base_url = address.into();
            assert_eq!(draft.problem(), None, "{address}");
            assert_eq!(draft.config(None)["baseUrl"], address.trim());
        }
        assert_eq!(draft.config(None)["apiKey"], "");
    }

    #[test]
    fn an_edit_changes_what_the_user_changed_and_keeps_the_rest() {
        let mut draft = Draft::of(&saved());
        assert!(draft.asks_address() && !draft.needs_key());
        assert_eq!(draft.saved_key(), SavedKey::Kept);
        assert_eq!(draft.name(), "Desk");
        // Nothing changed: all goes back as it came, the unknown field and the key's mark too.
        assert_eq!(draft.config(Some(&saved())), saved());
        // Meanwhile another client turned it on and moved it: both stay.
        let mut latest = saved();
        latest["enabled"] = json!(true);
        latest["baseUrl"] = json!("http://attic:1234/v1");
        draft.label = "Attic".into();
        let mut wanted = latest.clone();
        wanted["label"] = json!("Attic");
        assert_eq!(draft.config(Some(&latest)), wanted);
        // An emptied name goes: the server takes none that is empty.
        draft.label = " ".into();
        assert!(draft.config(Some(&latest)).get("label").is_none());
    }

    #[test]
    fn a_typed_key_goes_to_the_address_that_the_form_shows() {
        let draft = with_key(Draft::of(&saved()), "sk-2");
        assert_eq!(draft.base_url, "http://desk:1234/v1");
        // Meanwhile another client moved the generator, and turned it on.
        let mut latest = saved();
        latest["enabled"] = json!(true);
        latest["baseUrl"] = json!("http://attic:1234/v1");
        let mut wanted = latest.clone();
        wanted["apiKey"] = json!("sk-2");
        wanted["baseUrl"] = json!("http://desk:1234/v1");
        assert_eq!(draft.config(Some(&latest)), wanted);
        // Spaces are no key: the generator stays where it was moved.
        let blank = with_key(Draft::of(&saved()), "  ");
        assert_eq!(blank.config(Some(&latest)), latest);
    }

    #[test]
    fn a_reference_to_a_secret_goes_back_as_it_came() {
        let reference = json!({"provider": "op", "reference": "op://vault/item/key", "later": 1});
        let mut entry = saved();
        entry["apiKey"] = reference.clone();
        let mut draft = Draft::of(&entry);
        draft.label = "Renamed".into();
        assert_eq!(draft.saved_key(), SavedKey::Reference("op".into()));
        assert_eq!(draft.config(Some(&entry))["apiKey"], reference);
    }

    #[test]
    fn a_saved_key_is_lost_with_its_address() {
        let mut draft = Draft::of(&saved());
        for same in ["http://desk:1234/v1", " http://desk:1234/v1/ "] {
            draft.base_url = same.into();
            assert!(!draft.loses_key(), "{same}");
        }
        draft.base_url = "http://elsewhere:1234/v1".into();
        assert!(draft.loses_key());
        assert!(!with_key(draft.clone(), "sk-2").loses_key());
        let mut entry = saved();
        entry["apiKey"] = json!("");
        let mut keyless = Draft::of(&entry);
        keyless.base_url = "http://elsewhere:1234/v1".into();
        assert!(!keyless.loses_key());
        assert!(!Draft::new().loses_key());
    }

    #[test]
    fn a_known_service_that_is_edited_keeps_its_address_to_itself() {
        let mut entry = saved();
        entry["baseUrl"] = json!("https://api.openai.com/v1");
        assert!(!Draft::of(&entry).asks_address());
        entry["baseUrl"] = json!("http://localhost:11434/v1");
        assert!(Draft::of(&entry).asks_address());
    }

    #[test]
    fn a_message_never_shows_the_typed_key() {
        let draft = with_key(Draft::new(), " sk-\"1 ");
        let said = r#"Refused sk-"1, sent as {"apiKey":"sk-\"1"}."#;
        let dots = "\u{2022}\u{2022}\u{2022}";
        assert_eq!(
            draft.without_key(said),
            format!(r#"Refused {dots}, sent as {{"apiKey":"{dots}"}}."#)
        );
        assert_eq!(Draft::new().without_key("Refused"), "Refused");
    }

    #[test]
    fn a_malformed_entry_opens_as_an_empty_form() {
        for entry in [json!(null), json!(7), json!({"baseUrl": 3, "label": []})] {
            let draft = Draft::of(&entry);
            assert_eq!(draft.problem(), Some(Problem::AddressMissing));
        }
    }
}
