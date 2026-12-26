//! The page and its dialogs, against a server that answers what the tests say. No model is
//! downloaded: the server of the tests only says that one is.

mod read_aloud;

use std::time::Duration;

use eframe::egui::{Key, Modifiers, Vec2};
use pluto_core::voice::Model;
use serde_json::{Value, json};

use super::*;
use crate::ui::voice::testing::{ALL, Desk, ENGLISH_ONLY, PARAKEET, SENSEVOICE, TURBO, catalogue};

const SIZE: Vec2 = Vec2::new(1440.0, 1400.0);
const KEY: &str = "sk-test-7Q2XPAIR";

fn idle(app: &App) -> bool {
    app.voice.models.is_some() && !app.voice.asking(|_| true)
}

/// The page as it opens, before a server whose model knows the person's languages.
fn page() -> Desk {
    page_with(|_| ())
}

fn page_with(before: impl FnOnce(&mut Desk)) -> Desk {
    let mut desk = Desk::new(SIZE, ALL);
    before(&mut desk);
    desk.client.open(VOICE_PAGE);
    desk.settle();
    desk
}

impl Desk {
    fn setting(&mut self, key: &str) -> Value {
        self.app().client_settings[key].clone()
    }

    /// Opens the list `name` and takes `choice` in it, looking for it when it is out of view.
    fn choose(&mut self, name: &str, choice: &str) {
        self.client.click_named(name);
        self.client.steps(2);
        if self.client.shows("Search…") {
            // A long list: the choice may be out of view.
            self.client.type_text(choice);
            self.client.press(Key::Enter);
        } else {
            self.client.click(choice);
        }
        self.client.steps(2);
    }
}

fn cloud(provider: &str) -> Value {
    json!({"kind": "cloud", "environmentId": "e", "provider": provider})
}

#[test]
fn the_page_asks_when_it_opens_and_no_more() {
    let mut desk = Desk::new(SIZE, ALL);
    desk.client.open(0);
    assert!(desk.asked_nothing());
    desk.client.open(VOICE_PAGE);
    desk.settle();
    let mut paths = desk.server.paths();
    paths.sort();
    assert_eq!(paths, ["cloud/keys", "models", "status"]);
    let model = "Parakeet V3 \u{b7} 705 MB \u{b7} Recognises 25 languages by itself";
    assert!(desk.client.shows(model));
    // Nothing polls nor redraws once it is there.
    assert!(desk.client.rest() > Duration::from_secs(1));
    assert!(desk.asked_nothing());
    // It may have changed since: another client can use the page too.
    desk.client.open(0);
    desk.client.open(VOICE_PAGE);
    desk.settle();
    assert_eq!(desk.server.paths().len(), 3);
}

#[test]
fn an_older_server_is_asked_nothing_and_the_page_says_why() {
    let mut desk = Desk::new(SIZE, ALL);
    desk.announce(json!({}));
    desk.client.open(VOICE_PAGE);
    desk.client.steps(5);
    assert!(
        desk.client
            .mentions("Workshop runs a server that does not turn speech into text.")
    );
    assert!(!desk.client.shows("Your dictionary"));
    assert!(desk.asked_nothing() && desk.client.toasts().is_empty());

    // Without a model of its own, it still speaks to the services.
    let mut desk = Desk::new(SIZE, ALL);
    desk.announce(json!({"cloudVoiceTranscription": true}));
    desk.client.open(VOICE_PAGE);
    desk.client.wait(|app| app.voice.keys.is_some());
    assert_eq!(desk.server.paths(), ["cloud/keys"]);
    assert!(
        desk.client
            .mentions("Workshop can’t transcribe audio itself.")
    );
    desk.client.click_named("Transcribe with");
    assert!(desk.client.shows("ElevenLabs") && !desk.client.shows("Nothing leaves it"));
}

#[test]
fn a_question_that_failed_is_asked_again_when_told_to() {
    let mut desk = Desk::new(SIZE, ALL);
    desk.server
        .say("models", 500, &json!({"message": "The catalogue is gone."}));
    desk.client.open(VOICE_PAGE);
    desk.settle();
    desk.client.steps(10);
    assert!(desk.client.shows("The catalogue is gone."));
    assert_eq!(desk.server.paths().len(), 3);
    desk.models(PARAKEET, &[PARAKEET]);
    desk.client.click("Try again");
    desk.settle();
    assert!(!desk.client.shows("The catalogue is gone."));
    assert!(desk.client.mentions("Parakeet V3 \u{b7} 705 MB"));

    // This machine cannot run one.
    let desk = page_with(|desk| {
        let status = json!({"supported": false, "reason": "It needs AVX2."});
        desk.server.say("status", 200, &status);
    });
    assert!(
        desk.client
            .shows("Workshop can’t transcribe audio: It needs AVX2.")
    );
    assert!(!desk.client.mentions("Hugging Face") && !desk.client.shows("Models"));
}

#[test]
fn a_model_is_downloaded_by_the_button_that_says_how_much_and_from_where() {
    let mut desk = page_with(|desk| desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]));
    assert!(
        desk.client
            .mentions("Parakeet Unified understands only English.")
    );
    desk.client.steps(20);
    desk.settle();
    assert_eq!(desk.server.paths().len(), 3);
    desk.catalogue(
        ENGLISH_ONLY,
        &[ENGLISH_ONLY],
        &[(PARAKEET, "downloading", 184_877_144)],
    );
    desk.client.click("Download 705 MB from Hugging Face");
    assert_eq!(
        desk.asked("models/download").json(),
        json!({"modelId": PARAKEET})
    );
    let arriving = |app: &App| app.voice.models.iter().flatten().any(Model::arriving);
    desk.client.wait(arriving);
    assert!(desk.client.shows("705 MB \u{b7} 25% downloaded"));
    // Its progress is asked for once a second, while the page shows it.
    assert!(desk.client.frame(0.0) <= Duration::from_secs(1));
    desk.client.open(0);
    desk.server.paths();
    assert!(desk.client.rest() > Duration::from_secs(1));
    // The download itself is still on its way.
    assert!(desk.server.paths().is_empty());

    // It ends while the page is closed: it is selected all the same.
    let models = |active| json!({"models": catalogue(active, &[ENGLISH_ONLY, PARAKEET], &[])});
    desk.server.say("models/select", 200, &models(PARAKEET));
    desk.server
        .say("models/download", 200, &models(ENGLISH_ONLY));
    assert_eq!(
        desk.asked("models/select").json(),
        json!({"modelId": PARAKEET})
    );
    desk.settle();
}

#[test]
fn a_download_can_be_given_up() {
    let none = json!({"models": catalogue(ENGLISH_ONLY, &[], &[])});
    let mut desk = page_with(|desk| {
        desk.catalogue(ENGLISH_ONLY, &[], &[(PARAKEET, "downloading", 1000)]);
        desk.server.say("models/cancel", 200, &none);
    });
    desk.server.paths();
    // Whoever started it.
    desk.server.say("models", 200, &none);
    // It is in the list of the models too.
    let texts = desk.client.texts();
    let cancel = texts.iter().find(|(text, _)| text == "Cancel");
    desk.client.click_at(cancel.expect("a button").1.center());
    assert_eq!(
        desk.asked("models/cancel").json(),
        json!({"modelId": PARAKEET})
    );
    desk.settle();
    assert!(desk.client.shows("Download 705 MB from Hugging Face"));
    assert!(desk.app().voice.trouble.is_none());
}

#[test]
fn automatic_is_the_default_and_no_language_needs_another_model() {
    let mut desk = page();
    assert_eq!(desk.setting("speechLanguage"), "auto");
    assert!(desk.client.shows("Automatic"));
    let about = "Parakeet V3 recognises the language of each message, among 25: change it as you \
                 like.";
    assert!(desk.client.shows(about));
    for language in ["French", "English", "Automatic"] {
        desk.choose("Language", language);
        assert!(!desk.client.mentions("Hugging Face"), "{language}");
    }
    desk.choose("Language", "French");
    assert_eq!(desk.setting("speechLanguage"), "fr");
    assert!(desk.client.mentions("Every message is written in French."));
    assert!(
        desk.client
            .mentions("Choose Automatic to change from one message to the next.")
    );
    // One it does not know: another model does, and is there or not.
    desk.choose("Language", "Japanese");
    assert!(desk.client.mentions("Parakeet V3 does not know Japanese."));
    assert!(desk.client.shows("Download 845 MB from Hugging Face"));

    // English alone, chosen: T3's own model will do.
    let mut desk = page_with(|desk| desk.models(ENGLISH_ONLY, &[]));
    assert!(desk.client.shows("Download 705 MB from Hugging Face"));
    desk.choose("Language", "English");
    assert!(desk.client.shows("Download 697 MB from Hugging Face"));
    assert!(
        desk.client
            .shows("Parakeet Unified understands only English.")
    );
}

#[test]
fn a_model_of_few_languages_says_which() {
    let few = "SenseVoice tells apart only Chinese, Cantonese, English, Japanese and Korean";
    // In use, on a system in English: the page names them, and proposes one that knows more.
    let mut desk = page_with(|desk| {
        desk.speaks(&["en"]);
        desk.models(SENSEVOICE, &[SENSEVOICE]);
    });
    let about = format!("{few}: what is said in another comes out as one of them.");
    assert!(desk.client.shows(&about), "{:?}", desk.client.texts());
    assert!(desk.client.shows("Download 705 MB from Hugging Face"));
    // One of them, chosen: it writes it, and nothing more is wanted.
    desk.choose("Language", "Chinese");
    assert!(desk.client.mentions("Every message is written in Chinese."));
    assert!(!desk.client.mentions("Hugging Face"));

    // There and not in use: its row names them, and another is proposed.
    let desk = page_with(|desk| {
        desk.speaks(&["ja"]);
        desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY, SENSEVOICE]);
    });
    assert!(
        desk.client
            .mentions("Tells apart only Chinese, Cantonese, English, Japanese and Korean")
    );
    assert!(!desk.client.mentions("It is already on Workshop"));
    assert!(desk.client.shows("Download 845 MB from Hugging Face"));
}

#[test]
fn the_filler_words_are_those_the_server_drops() {
    let mut desk = page();
    // Under Automatic the server drops none that belongs to a language.
    let any = "Drop “uh” and “hmm” from transcripts. A language chosen above drops its own \
               too: “um” in English, “euh” in French.";
    assert!(desk.client.shows(any), "{:?}", desk.client.texts());
    for (language, about) in [
        ("English", "Drop “um”, “uh” and “hmm” from transcripts."),
        ("French", "Drop “euh”, “uh” and “hmm” from transcripts."),
        ("German", "Drop “äh”, “uh” and “hmm” from transcripts."),
        ("Italian", "Drop “uh” and “hmm” from transcripts."),
    ] {
        desk.choose("Language", language);
        assert!(desk.client.shows(about), "{language}");
    }
    // A model that knows English alone writes it, whatever is wished.
    let desk = page_with(|desk| desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]));
    assert!(
        desk.client
            .shows("Drop “um”, “uh” and “hmm” from transcripts.")
    );
}

#[test]
fn a_download_the_client_no_longer_waits_for_goes_on() {
    let mut desk = page_with(|desk| desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]));
    let arriving = |bytes| [(PARAKEET, "downloading", bytes)];
    desk.catalogue(ENGLISH_ONLY, &[ENGLISH_ONLY], &arriving(184_877_144));
    desk.server.paths();
    desk.client.click("Download 705 MB from Hugging Face");
    desk.asked("models/download");
    // Half an hour later the request ends, or a proxy ends it. The server goes on.
    desk.server.say("models/download", 504, &json!({}));
    desk.client.wait(|app| {
        !app.voice
            .asking(|call| matches!(call, pluto_core::voice::Call::Download(_)))
    });
    desk.settle();
    assert!(desk.client.shows("705 MB \u{b7} 25% downloaded"));
    assert_eq!(desk.app().voice.trouble, None);
    // It is followed as before, and used once it is there.
    let there = |active| json!({"models": catalogue(active, &[ENGLISH_ONLY, PARAKEET], &[])});
    desk.server.say("models/select", 200, &there(PARAKEET));
    desk.server.say("models", 200, &there(ENGLISH_ONLY));
    let selected = |app: &App| {
        let mut models = app.voice.models.iter().flatten();
        models.any(|model| model.active && model.id == PARAKEET)
    };
    desk.client.wait(selected);
    assert_eq!(desk.app().voice.trouble, None);

    // The server gave it up meanwhile: it says so.
    let mut desk = page_with(|desk| desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]));
    desk.catalogue(ENGLISH_ONLY, &[ENGLISH_ONLY], &arriving(184_877_144));
    desk.client.click("Download 705 MB from Hugging Face");
    desk.server.say("models/download", 504, &json!({}));
    desk.client.wait(|app| {
        !app.voice
            .asking(|call| matches!(call, pluto_core::voice::Call::Download(_)))
    });
    desk.settle();
    desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]);
    desk.client.wait(|app| app.voice.trouble.is_some());
    assert!(desk.client.mentions("Could not download the model."));
    assert!(desk.client.mentions("The server answered 504."));
}

#[test]
fn a_key_typed_enters_no_undo_history() {
    let mut desk = page();
    desk.choose("Transcribe with", "Grok Voice Transcribe");
    desk.client.type_text(KEY);
    let typed = |desk: &mut Desk| match &desk.app().voice.page.dialog {
        Some(Dialog::Cloud(cloud)) => cloud.typed.to_string(),
        _ => panic!("no dialog"),
    };
    assert_eq!(typed(&mut desk), KEY);
    let command = |desk: &mut Desk, key: Key| {
        let harness = &desk.client.harness;
        harness.key_press_modifiers(Modifiers::COMMAND, key);
        desk.client.steps(3);
    };
    // A field remembers what stays in it for a second. Erased, it does not come back.
    desk.client.frame(2.0);
    desk.client.frame(2.0);
    command(&mut desk, Key::A);
    desk.client.press(Key::Backspace);
    assert_eq!(typed(&mut desk), "");
    command(&mut desk, Key::Z);
    assert_eq!(typed(&mut desk), "");
}

#[test]
fn a_model_that_cannot_tell_languages_apart_is_said_to_write_english() {
    const COHERE: &str = "handy-computer/cohere-transcribe-03-2026-gguf";
    let mut desk = page_with(|desk| desk.models(COHERE, &[COHERE]));
    let about = "Cohere Transcribe does not recognise the language: it writes English.";
    assert!(desk.client.shows(about));
    assert!(desk.client.shows("Download 705 MB from Hugging Face"));
    desk.choose("Language", "French");
    assert!(!desk.client.shows("Download 705 MB from Hugging Face"));
}

#[test]
fn a_long_list_is_searched_and_driven_by_the_keyboard() {
    let mut desk = page_with(|desk| desk.models(TURBO, &[TURBO]));
    desk.client.click_named("Language");
    // The system's own languages come first.
    let texts = desk.client.texts();
    let place = |label: &str| {
        let found = texts.iter().rfind(|(text, _)| text == label);
        found.map(|(_, rect)| rect.top()).unwrap()
    };
    assert!(place("Automatic") < place("English") && place("French") < place("Arabic"));
    desk.client.type_text("jap");
    assert!(desk.client.shows("Japanese") && !desk.client.shows("Arabic"));
    desk.client.press(Key::Enter);
    assert_eq!(desk.setting("speechLanguage"), "ja");
    assert_eq!(desk.client.focused().as_deref(), Some("Language"));
    // Enter opens it again, which this same press does not answer.
    desk.client.press(Key::Enter);
    assert!(desk.client.shows("Arabic"));
    desk.client.press(Key::ArrowUp);
    desk.client.press(Key::Enter);
    assert_ne!(desk.setting("speechLanguage"), "ja");
    desk.client.press(Key::Enter);
    desk.client.type_text("nothing like it");
    assert!(desk.client.shows("Nothing found."));
    desk.client.press(Key::Enter);
    // Escape closes the list, and leaves the settings open.
    desk.client.press(Key::Escape);
    assert!(!desk.client.shows("Nothing found."));
    assert_eq!(desk.app().settings_page, Some(VOICE_PAGE));

    // A short one has no search.
    desk.client.click_named("Dictation shortcut");
    desk.client.press(Key::ArrowDown);
    desk.client.press(Key::Enter);
    assert_eq!(desk.setting("voiceShortcutMode"), "hold");
    assert!(desk.client.shows("Record while held. Ctrl+Shift+D."));
}

#[test]
fn a_cloud_service_is_used_once_its_reach_was_said() {
    let mut desk = page();
    assert_eq!(desk.setting("voiceDestination"), Value::Null);
    desk.choose("Transcribe with", "OpenAI");
    assert!(desk.client.shows("Use OpenAI for dictation?"));
    let said = "After you stop, Workshop sends your recording and vocabulary hints, including \
                project names, to OpenAI.";
    assert!(desk.client.shows(said));
    assert_eq!(desk.setting("voiceDestination"), Value::Null);
    desk.client.click("Cancel");
    assert_eq!(desk.setting("voiceDestination"), Value::Null);
    // The press that takes the choice does not answer the question it opens.
    desk.client.click_named("Transcribe with");
    desk.client.press(Key::ArrowDown);
    desk.client.press(Key::Enter);
    assert!(desk.client.shows("Use OpenAI for dictation?"));
    assert_eq!(desk.setting("voiceDestination"), Value::Null);
    desk.client.click("Enable");
    assert_eq!(desk.setting("voiceDestination"), cloud("openai"));
    // The page goes on saying it.
    assert!(desk.client.shows(said));
    assert!(
        desk.client
            .shows("Saved on Workshop, and never shown again.")
    );
    assert!(!desk.client.shows("Models"));
    assert!(
        desk.client
            .mentions("OpenAI recognises the language of each message")
    );

    desk.choose("Transcribe with", "Off");
    assert_eq!(desk.setting("voiceDestination"), "off");
    assert!(!desk.client.shows("Language") && !desk.client.shows("Clean up transcripts"));
    desk.choose("Transcribe with", "Workshop");
    let here = json!({"kind": "environment", "environmentId": "e"});
    assert_eq!(desk.setting("voiceDestination"), here);
}

#[test]
fn a_key_goes_to_the_server_and_nowhere_else() {
    let mut desk = page();
    desk.server.paths();
    desk.choose("Transcribe with", "Grok Voice Transcribe");
    // Without a key, it cannot be enabled.
    desk.client.click("Save and enable");
    assert!(desk.asked_nothing());
    assert_eq!(desk.client.focused().as_deref(), Some("xAI API key"));
    desk.client.type_text(KEY);
    assert!(!desk.client.mentions(KEY));
    desk.client.press(Key::Enter);
    let asked = desk.asked("cloud/xai/key");
    assert_eq!(asked.json(), json!({"key": KEY}));
    assert!(desk.client.shows("Saving…"));
    assert_eq!(desk.setting("voiceDestination"), Value::Null);

    // Refused: the dialog stays, and says so.
    desk.server.say(
        "cloud/xai/key",
        500,
        &json!({"message": "The vault is locked."}),
    );
    desk.settle();
    assert!(desk.client.shows("The vault is locked."));
    assert_eq!(desk.setting("voiceDestination"), Value::Null);

    desk.server.say("cloud/xai/key", 204, &Value::Null);
    desk.client.click_named("xAI API key");
    desk.client.type_text(KEY);
    desk.client.click("Save and enable");
    desk.settle();
    assert_eq!(desk.setting("voiceDestination"), cloud("xai"));
    assert_eq!(desk.client.toasts(), ["xAI API key saved"]);
    let written = desk.app().client_settings.to_string();
    assert!(!written.contains(KEY) && !desk.client.mentions(KEY));

    // Removed, once asked.
    desk.client.click("Remove");
    desk.server.paths();
    desk.client.click("Remove key");
    assert_eq!(desk.asked("cloud/xai/key").json(), json!({"key": null}));
    desk.settle();
    assert!(desk.client.shows("Nothing is sent to xAI without one."));
}

#[test]
fn a_late_answer_about_a_key_leaves_the_page_as_it_is() {
    // The page closes, and opens again on another service, or on the same one.
    for service in ["OpenAI", "Grok Voice Transcribe"] {
        for (status, notice) in [
            (204, "xAI API key saved"),
            (500, "Could not change the API key"),
        ] {
            let mut desk = page();
            desk.server.paths();
            desk.choose("Transcribe with", "Grok Voice Transcribe");
            desk.client.type_text(KEY);
            desk.client.press(Key::Enter);
            desk.asked("cloud/xai/key");
            desk.client.open(0);
            desk.client.open(VOICE_PAGE);
            desk.choose("Transcribe with", service);
            let answer = json!({"message": "The vault is locked."});
            desk.server.say("cloud/xai/key", status, &answer);
            desk.settle();
            let dialog = format!("Use {service} for dictation?");
            assert!(desk.client.shows(&dialog), "{service} {status}");
            assert_eq!(desk.client.toasts(), [notice]);
            assert!(!matches!(&desk.app().voice.page.dialog,
                Some(Dialog::Cloud(cloud)) if cloud.failure.is_some()));
            // Nor does it send recordings where nobody said yes.
            assert_eq!(desk.setting("voiceDestination"), Value::Null);
        }
    }
}

#[test]
fn another_server_gets_no_key_typed_for_the_last() {
    let mut desk = page();
    desk.choose("Transcribe with", "Grok Voice Transcribe");
    desk.client.type_text(KEY);
    desk.app().forget_server();
    assert!(desk.app().voice.page.dialog.is_none() && desk.app().voice.keys.is_none());
}

#[test]
fn a_client_without_the_right_changes_nothing_on_the_server() {
    let mut desk = Desk::new(SIZE, &["orchestration:operate"]);
    desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]);
    desk.client.open(VOICE_PAGE);
    desk.settle();
    desk.server.paths();
    // What its connection may do changed, says a notice over the page.
    desk.client.read();
    desk.client.click("Dismiss");
    assert!(desk.client.mentions("Needs an admin."));
    desk.client.click("Download 705 MB from Hugging Face");
    desk.client.click_named("Delete Parakeet Unified");
    assert!(desk.app().voice.page.dialog.is_none() && desk.asked_nothing());
    desk.choose("Transcribe with", "Grok Voice Transcribe");
    assert!(
        desk.client
            .shows("Ask an administrator on Workshop to add an API key.")
    );
    assert!(!desk.client.has_named("xAI API key"));
}

#[test]
fn openrouters_model_is_chosen_among_those_it_offers() {
    let models = json!({"models": [{"id": "openai/whisper-large-v3-turbo", "name": "Whisper"},
        {"id": "nvidia/parakeet", "name": "Parakeet at NVIDIA"}]});
    let mut desk = page_with(|desk| {
        desk.server.say("cloud/openrouter/models", 200, &models);
        desk.server
            .say("cloud/keys", 200, &json!({"openrouter": true}));
        desk.app().client_settings["voiceDestination"] = cloud("openrouter");
    });
    assert!(desk.client.shows("Whisper"));
    assert!(
        desk.client
            .mentions("OpenRouter chooses who runs your model.")
    );
    desk.choose("Model", "Parakeet at NVIDIA");
    let mut chosen = cloud("openrouter");
    chosen["model"] = json!("nvidia/parakeet");
    assert_eq!(desk.setting("voiceDestination"), chosen);
}

#[test]
fn what_another_client_chose_is_kept_until_it_is_changed() {
    let unknown = json!({"kind": "device", "deviceId": "mac", "more": [1]});
    let mut desk = page_with(|desk| {
        desk.app().client_settings["voiceDestination"] = unknown.clone();
        desk.app().client_settings["voiceShortcutMode"] = json!("whistle");
    });
    assert!(desk.client.mentions("does not know “device”"));
    assert!(desk.client.shows("whistle"));
    desk.client.click_named("Remove filler words");
    assert_eq!(desk.setting("speechRemoveFillerWords"), false);
    assert_eq!(desk.setting("voiceDestination"), unknown);
    assert_eq!(desk.setting("voiceShortcutMode"), "whistle");
}

#[test]
fn the_switches_change_their_own_setting() {
    let mut desk = page();
    // It spends the text model's quota: nobody has it without asking.
    assert_eq!(desk.setting("speechCleanup"), false);
    for (name, key, after) in [
        ("Clean up transcripts", "speechCleanup", true),
        ("Silence filtering", "speechSilenceFiltering", false),
        ("Remove filler words", "speechRemoveFillerWords", false),
    ] {
        desk.client.click_named(name);
        assert_eq!(desk.setting(key), after, "{name}");
    }
    // Only a model that translates offers it.
    assert!(!desk.client.has_named("Translate to English"));
    let mut desk = page_with(|desk| desk.models(TURBO, &[TURBO]));
    desk.client.click_named("Translate to English");
    assert_eq!(desk.setting("speechTranslateToEnglish"), true);
}

#[test]
fn the_dictionary_takes_words_and_their_misspellings() {
    let mut desk = page();
    let field = "Add a word or phrase to the dictionary";
    desk.client.click_named(field);
    desk.client.type_text("commit, Pluto,,  pull   request ");
    desk.client.press(Key::Enter);
    let word = |term: &str, aliases: &[&str]| json!({"term": term, "aliases": aliases});
    let words = json!([
        word("commit", &[]),
        word("Pluto", &[]),
        word("pull request", &[])
    ]);
    assert_eq!(desk.setting("speechCustomWords"), words);
    // The next word can be typed at once.
    assert_eq!(desk.client.focused().as_deref(), Some(field));
    desk.client.type_text("pluto");
    desk.client.click("Add");
    assert!(desk.client.shows("“pluto” is already in your dictionary."));

    desk.client.click_named("Add a misspelling of commit");
    desk.client.type_text("comite");
    desk.client.press(Key::Enter);
    assert_eq!(
        desk.setting("speechCustomWords")[0],
        word("commit", &["comite"])
    );
    assert!(desk.client.shows("← comite"));
    // Escape gives the field up, not the page.
    desk.client.click_named("Add a misspelling of Pluto");
    desk.client.type_text("plouto");
    desk.client.press(Key::Escape);
    assert_eq!(desk.app().settings_page, Some(VOICE_PAGE));
    assert!(!desk.client.has_named("Misspelling of Pluto"));
    desk.client.click_named("Remove Pluto");
    let words = json!([word("commit", &["comite"]), word("pull request", &[])]);
    assert_eq!(desk.setting("speechCustomWords"), words);
}

#[test]
fn restoring_the_defaults_keeps_the_dictionary_and_what_was_agreed_to() {
    let words = json!([{"term": "Pluto", "aliases": []}]);
    let mut desk = page_with(|desk| {
        desk.app().client_settings["speechCustomWords"] = words.clone();
        desk.app().client_settings["voiceDestination"] = json!("off");
        desk.app().client_settings["speechLanguage"] = json!("fr");
    });
    desk.client.open(0);
    desk.client.click("Restore device defaults");
    assert_eq!(desk.setting("speechLanguage"), "auto");
    assert_eq!(desk.setting("speechCustomWords"), words);
    assert_eq!(desk.setting("voiceDestination"), "off");
}

#[test]
fn the_models_are_used_removed_and_downloaded_from_their_list() {
    let mut desk = page_with(|desk| desk.models(PARAKEET, &[PARAKEET, ENGLISH_ONLY]));
    desk.server.paths();
    assert!(!desk.client.shows("Whisper Turbo"));
    desk.client.click("Show all 4");
    assert!(desk.client.shows("Whisper Turbo") && desk.client.shows("Show fewer"));

    // From the list, a download asks first: its button does not say how much.
    desk.client.click_named("Download Whisper Turbo");
    assert!(desk.client.shows("Download Whisper Turbo?") && desk.asked_nothing());
    desk.client.click("Cancel");
    assert!(desk.asked_nothing());
    desk.client.click_named("Download Whisper Turbo");
    desk.client.click("Download 845 MB from Hugging Face");
    assert_eq!(
        desk.asked("models/download").json(),
        json!({"modelId": TURBO})
    );
    let all = [PARAKEET, ENGLISH_ONLY];
    let failed = json!({"message": "No route to huggingface.co."});
    desk.server.say("models/download", 500, &failed);
    desk.settle();
    assert!(desk.client.mentions("No route to huggingface.co."));

    desk.server.paths();
    let models = json!({"models": catalogue(ENGLISH_ONLY, &all, &[])});
    desk.server.say("models/select", 200, &models);
    desk.client.click_named("Use Parakeet Unified");
    assert_eq!(
        desk.asked("models/select").json(),
        json!({"modelId": ENGLISH_ONLY})
    );
    desk.settle();

    desk.client.click_named("Delete Parakeet V3");
    assert!(desk.client.shows("Delete Parakeet V3?"));
    desk.server.paths();
    desk.client.click("Delete");
    assert_eq!(
        desk.asked("models/remove").json(),
        json!({"modelId": PARAKEET})
    );
    let models = json!({"models": catalogue(ENGLISH_ONLY, &[ENGLISH_ONLY], &[])});
    desk.server.say("models/remove", 200, &models);
    desk.settle();
    assert!(!desk.client.has_named("Delete Parakeet V3"));
}

#[test]
fn a_state_that_is_not_known_is_shown_as_it_is() {
    let mut models = catalogue(PARAKEET, &[PARAKEET], &[]);
    models[2]["state"] = json!("defragmenting");
    let mut desk = page_with(|desk| {
        desk.server.say("models", 200, &json!({"models": models}));
    });
    desk.client.click("Show all 4");
    assert!(desk.client.mentions("“defragmenting”"));
    assert!(!desk.client.has_named("Download Whisper Turbo"));
}

#[test]
fn a_lost_connection_is_said_and_the_page_comes_back() {
    let mut desk = page();
    desk.lose_connection();
    desk.client.steps(3);
    assert!(desk.client.shows("Not connected to the server."));
    // What is this device's own can still be changed.
    assert!(desk.client.shows("Your dictionary") && desk.client.shows("Silence filtering"));
}

#[test]
fn the_keyboard_reaches_every_control() {
    let mut desk = page();
    let field = "Add a word or phrase to the dictionary";
    desk.client.click_named("Transcribe with");
    desk.client.press(Key::Escape);
    assert_eq!(desk.client.focused().as_deref(), Some("Transcribe with"));
    let reached = desk.client.tabs(8);
    let expected = [
        "Language",
        "Clean up transcripts",
        field,
        "Dictation shortcut",
        "Silence filtering",
        "Remove filler words",
        "Show all 4",
        "Delete Parakeet V3",
    ];
    assert_eq!(reached, expected);
}

#[test]
fn the_search_leads_to_the_rows() {
    let mut desk = page();
    for (query, row) in [
        ("dictation", "Transcribe with"),
        ("glossary", "Dictionary"),
        ("whisper", "Transcription models"),
    ] {
        let found = crate::ui::settings_search::search(query, true);
        let found = found.iter().find(|found| found.title == row).expect(row);
        assert_eq!(found.page, VOICE_PAGE);
        let target = found.target.clone();
        desk.app().open_settings_result(VOICE_PAGE, target);
        desk.client.steps(3);
        // The row that has it takes the pulse.
        let target = desk.app().settings_target.as_ref();
        assert!(
            target.is_some_and(|target| target.pulse_from.is_some()),
            "{row}"
        );
    }
}

/// Pictures of the page, for whoever wants to look at them. The window is never narrower than 720
/// points; 360 are those of a compositor that does not ask.
#[test]
fn pictures() {
    let words = json!([{"term": "commit", "aliases": ["comite", "comité"]},
        {"term": "Pluto", "aliases": []}, {"term": "pull request", "aliases": ["poule request"]},
        {"term": "worktree", "aliases": []}]);
    for size in [(1440.0, 1500.0), (720.0, 1700.0), (360.0, 2000.0)] {
        let size = Vec2::from(size);
        let shown = |name: &str, active: &str, installed: &[&str]| {
            let mut desk = Desk::new(size, ALL);
            desk.models(active, installed);
            desk.app().client_settings["speechCustomWords"] = words.clone();
            desk.client.open(VOICE_PAGE);
            desk.settle();
            desk.client.picture(name);
            desk
        };
        let mut desk = shown("voice-ready", PARAKEET, &[PARAKEET]);
        desk.client.click_named("Language");
        desk.client.picture("voice-languages");
        desk.client.press(Key::Escape);
        desk.client.click_named("Transcribe with");
        desk.client.picture("voice-destinations");
        desk.client.click("Grok Voice Transcribe");
        desk.client.type_text(KEY);
        desk.client.picture("voice-key");
        desk.client.click("Cancel");
        desk.app().client_settings["voiceDestination"] = cloud("openai");
        desk.client.picture("voice-cloud");

        shown("voice-few", SENSEVOICE, &[SENSEVOICE]);
        // Where nothing was chosen, and the server is not on this computer.
        desk.app().client_settings["voiceDestination"] = Value::Null;
        desk.app().connect.server = "http://203.0.113.7".into();
        desk.client.picture("voice-not-set");

        let mut desk = shown("voice-proposed", ENGLISH_ONLY, &[ENGLISH_ONLY]);
        if size.x < 600.0 {
            continue;
        }
        desk.client.click("Show all 4");
        desk.client.picture("voice-models");
        desk.catalogue(
            ENGLISH_ONLY,
            &[ENGLISH_ONLY],
            &[(PARAKEET, "downloading", 369_754_288)],
        );
        desk.app().forget_voice_lists();
        desk.client.wait(idle);
        desk.client.picture("voice-downloading");
    }
}
