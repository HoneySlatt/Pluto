//! *Read aloud* on the page. The server only says that a model comes, and scripts play the sample.

use pluto_core::read_aloud::{Catalog, SETTING, WORD_TIMING};

use super::*;
use crate::ui::read_aloud::testing::{Machine, catalog, says};

const TALL: Vec2 = Vec2::new(1440.0, 2400.0);
const MODELS: &str = "synthesis/local/models";
const DOWNLOAD: &str = "synthesis/local/models/download";
const KOKORO: &str = "kokoro";
const SAMPLE: &str = "This is Pluto. Your agent’s response is ready to read aloud.";
const MB: u64 = 1024 * 1024;

/// What was chosen, as it is saved: `service` on this server, and `more`.
fn chosen(service: &str, more: &Value) -> Value {
    let mut setting = json!({"provider": service, "environmentId": "e", "model": "", "voice": "",
        "speed": 1, "language": "auto", "skipCodeBlocks": true, "backgroundPlayback": true});
    for (key, value) in more.as_object().expect("fields") {
        setting[key] = value.clone();
    }
    setting
}

/// The server's own models: the state of the first and how much of it came, that of the second,
/// and that of the one that times the words.
fn local(kokoro: (&str, u64), piper: &str, timing: &str) -> Value {
    let install = |state: &str, size: u64, downloaded: u64| json!({"state": state, "size": size * MB, "downloaded": downloaded * MB});
    json!({"defaultModel": KOKORO, "supportsModelSelection": true, "supportsVoiceSelection": true,
        "speedAppliedByProvider": true, "models": [
            {"id": KOKORO, "name": "Kokoro", "description": "Natural and quick.",
                "voices": ["af", "ff"], "voiceNames": {"af": "Heart", "ff": "Siwis"},
                "languages": ["en", "fr", "ja"], "recommended": true,
                "install": install(kokoro.0, 320, kokoro.1)},
            {"id": "piper", "name": "Piper", "description": "", "voices": [], "languages": ["fr"],
                "install": install(piper, 60, 0)}],
        "wordTimingModel": install(timing, 180, 0)})
}

fn nothing_there() -> Value {
    local(("downloadable", 0), "downloadable", "downloadable")
}

/// The page in a window that shows all of it.
fn tall(before: impl FnOnce(&mut Desk)) -> Desk {
    let mut desk = Desk::new(TALL, ALL);
    before(&mut desk);
    // It is told in a row of its own, which would move the others while they are pressed.
    let ctx = desk.client.harness.ctx.clone();
    desk.app().read_aloud.look_for_players(&ctx);
    desk.client.wait(|app| app.read_aloud.looked());
    desk.client.open(VOICE_PAGE);
    desk.settle();
    desk
}

/// The page once `setting` was chosen, before a server that says this of what reads.
fn reading(setting: Value, path: &str, offers: &Value) -> Desk {
    let mut desk = tall(|desk| {
        desk.app().client_settings[SETTING] = setting;
        desk.server.say(path, 200, offers);
    });
    desk.client.wait(offered);
    desk.server.paths();
    desk
}

fn offered(app: &App) -> bool {
    app.read_aloud.offer.catalog.is_some()
}

fn catalogue_says(app: &App, check: impl Fn(&Catalog) -> bool) -> bool {
    app.read_aloud.offer.catalog.as_ref().is_some_and(check)
}

impl Desk {
    fn asked_no_voice(&mut self) {
        std::thread::sleep(Duration::from_millis(30));
        let asked = self.server.paths();
        let asked: Vec<_> = asked
            .iter()
            .filter(|path| path.starts_with("synthesis"))
            .collect();
        assert_eq!(asked, [""; 0]);
    }
}

#[test]
fn nothing_is_asked_nor_sent_before_a_choice() {
    let mut desk = tall(|_| ());
    assert!(desk.client.shows("Read aloud") && desk.client.has_named("Read-aloud provider"));
    assert!(!desk.client.shows("Playback speed.") && !desk.client.shows("Preview"));
    desk.asked_no_voice();
    // Each says whether the answers leave the server, and who pays.
    desk.client.click_named("Read-aloud provider");
    let listed = ["Grok TTS", "OpenRouter", "ElevenLabs", "A model of its own"];
    for label in listed {
        assert!(desk.client.shows(label), "{label}");
    }
    let texts = desk.client.texts();
    let billed = texts
        .iter()
        .filter(|(text, _)| text == "Billed, via Workshop");
    assert_eq!(billed.count(), 3);
    desk.client.press(Key::Escape);
    desk.choose("Read-aloud provider", "ElevenLabs");
    assert!(desk.client.shows("Read replies aloud with ElevenLabs?"));
    let said = "Replies you play are sent to ElevenLabs through Workshop, which bills its API \
                key. The key is shared with dictation.";
    assert!(desk.client.shows(said));
    desk.client.click("Cancel");
    assert_eq!(desk.setting(SETTING), Value::Null);
    desk.asked_no_voice();
}

#[test]
fn a_cloud_voice_is_used_once_the_server_has_its_key() {
    let mut desk = tall(|desk| {
        desk.server.say("synthesis/xai/models", 200, &catalog());
    });
    desk.choose("Read-aloud provider", "Grok TTS");
    desk.server.paths();
    desk.client.type_text(KEY);
    desk.client.press(Key::Enter);
    assert_eq!(desk.asked("cloud/xai/key").json(), json!({"key": KEY}));
    assert_eq!(desk.setting(SETTING), Value::Null);
    desk.server.say("cloud/xai/key", 204, &Value::Null);
    desk.settle();
    assert_eq!(desk.setting(SETTING), chosen("xai", &json!({})));
    // Dictation is what it was.
    assert_eq!(desk.setting("voiceDestination"), Value::Null);
    desk.client.wait(offered);
    assert!(desk.client.shows("Flash"));
    assert!(!desk.app().client_settings.to_string().contains(KEY));

    // A key that is there is used without another.
    let mut desk = tall(|desk| {
        desk.server
            .say("cloud/keys", 200, &json!({"openai": false, "xai": true}));
    });
    desk.server.hold("synthesis/xai/models");
    desk.choose("Read-aloud provider", "Grok TTS");
    desk.server.paths();
    desk.client.click("Use Grok TTS");
    assert_eq!(desk.setting(SETTING), chosen("xai", &json!({})));
    desk.asked("synthesis/xai/models");
    assert!(desk.client.shows("Loading voices…"));
    // Whose key it is, is said before it goes.
    desk.client.click("Remove");
    let said = "Everyone using xAI for dictation or read aloud on Workshop will lose access.";
    assert!(desk.client.shows(said));
}

#[test]
fn the_choices_are_saved_as_the_server_names_them() {
    let mut desk = tall(|desk| {
        let mut setting = chosen("elevenlabs", &json!({"voice": "gone", "later": [1]}));
        setting["model"] = json!("");
        desk.app().client_settings[SETTING] = setting;
        desk.server
            .say("synthesis/elevenlabs/models", 200, &catalog());
    });
    desk.client.wait(offered);
    let mut wished = chosen("elevenlabs", &json!({"voice": "gone", "later": [1]}));
    assert!(desk.client.shows("Flash") && desk.client.shows("gone"));
    let steps: [(&str, &str, Value); 5] = [
        ("Read-aloud voice", "Rachel", json!({"voice": "rachel"})),
        ("Read-aloud speed", "1.25×", json!({"speed": 1.25})),
        ("Read-aloud language", "French", json!({"language": "fr"})),
        (
            "Read-aloud language",
            "Automatic",
            json!({"language": "auto"}),
        ),
        ("Read-aloud voice", "Default", json!({"voice": ""})),
    ];
    for (list, choice, change) in steps {
        desk.choose(list, choice);
        for (key, value) in change.as_object().unwrap() {
            wished[key] = value.clone();
        }
        assert_eq!(desk.setting(SETTING), wished, "{list}: {choice}");
    }
    desk.client.click_named("Skip code blocks");
    wished["skipCodeBlocks"] = json!(false);
    assert_eq!(desk.setting(SETTING), wished);
    // None of it asked the server for anything, and nothing polls.
    desk.server.paths();
    assert!(desk.client.rest() > Duration::from_secs(1));
    desk.asked_no_voice();
}

#[test]
fn a_voice_that_no_list_has_is_typed() {
    let mut offers = catalog();
    offers["models"][0]["voices"] = json!([]);
    let setting = chosen("elevenlabs", &json!({}));
    let mut desk = reading(setting, "synthesis/elevenlabs/models", &offers);
    desk.client.click_named("Read-aloud voice");
    desk.client.type_text(" my-voice ");
    assert_eq!(desk.setting(SETTING)["voice"], "");
    desk.client.press(Key::Enter);
    assert_eq!(desk.setting(SETTING)["voice"], "my-voice");
    assert_eq!(desk.app().voice.page.voice, None);
}

#[test]
fn a_model_is_downloaded_then_chosen() {
    let setting = chosen("local", &json!({"voice": "x"}));
    let mut desk = reading(setting.clone(), MODELS, &nothing_there());
    // The one to begin with, and the others when asked.
    assert!(desk.client.shows("Kokoro") && !desk.client.shows("Piper"));
    assert!(
        desk.client
            .shows("Natural and quick.\nRecommended \u{b7} 3 languages \u{b7} 320 MB")
    );
    desk.client.click("Show all 2");
    let half = local(("downloading", 160), "downloadable", "downloadable");
    desk.server.say(MODELS, 200, &half);
    desk.client.click_named("Download Piper");
    assert_eq!(desk.asked(DOWNLOAD).json(), json!({"modelId": "piper"}));
    assert!(desk.client.shows("60 MB \u{b7} Starting download…"));
    desk.client
        .wait(|app| catalogue_says(app, Catalog::arriving));
    assert!(desk.client.shows("320 MB \u{b7} 50% downloaded"));
    // Looked at once a second, while the page shows it.
    assert!(desk.client.frame(0.0) <= Duration::from_secs(1));
    desk.client.open(0);
    desk.server.paths();
    assert!(desk.client.rest() > Duration::from_secs(1));
    desk.asked_no_voice();
    desk.client.open(VOICE_PAGE);
    // It is there: it reads from now on, with its own voice.
    let there = local(("downloadable", 0), "installed", "downloadable");
    desk.server.say(MODELS, 200, &there);
    desk.server.say(DOWNLOAD, 200, &there);
    desk.client
        .wait(|app| app.client_settings[SETTING]["model"] == "piper");
    let wished = chosen("local", &json!({"model": "piper"}));
    assert_eq!(desk.setting(SETTING), wished);
    assert!(desk.client.shows("Selected"));

    // Another service was chosen meanwhile: it is left as it is.
    let mut desk = reading(setting, MODELS, &nothing_there());
    desk.client.click_named("Download Kokoro");
    desk.asked(DOWNLOAD);
    desk.app().client_settings[SETTING] = chosen("elevenlabs", &json!({}));
    desk.server
        .say("synthesis/elevenlabs/models", 200, &catalog());
    desk.server.say(DOWNLOAD, 200, &there);
    desk.client.wait(|app| !app.read_aloud.offer.changing());
    desk.client.steps(5);
    assert_eq!(desk.setting(SETTING), chosen("elevenlabs", &json!({})));
}

#[test]
fn a_download_that_fails_or_is_given_up_says_so_or_not() {
    let mut desk = reading(chosen("local", &json!({})), MODELS, &nothing_there());
    // The disk is full.
    let failed = json!({"_tag": "EnvironmentInternalError"});
    desk.server.say(DOWNLOAD, 500, &failed);
    desk.client.click_named("Download Kokoro");
    desk.client
        .wait(|app| app.read_aloud.offer.trouble.is_some());
    let words = "Could not download the model. Check the environment’s connection and disk space.";
    assert!(desk.client.shows(words));
    desk.client.wait(|app| app.read_aloud.offer.fresh());
    // Another client downloads one.
    let busy = json!({"_tag": "EnvironmentRequestInvalidError", "reason": "speech_busy"});
    let coming = local(("downloading", 32), "downloadable", "downloadable");
    desk.server.say(DOWNLOAD, 409, &busy);
    desk.server.say(MODELS, 200, &coming);
    desk.client.click_named("Download Kokoro");
    assert!(!desk.client.shows(words));
    desk.client
        .wait(|app| catalogue_says(app, Catalog::arriving));
    let words = "Only one model can be downloaded or changed at a time.";
    assert!(desk.client.mentions(words));
    let stopped =
        |app: &App| !app.read_aloud.offer.changing() && !catalogue_says(app, Catalog::arriving);
    let cancel = "synthesis/local/models/cancel";
    desk.server.say(cancel, 200, &nothing_there());
    desk.server.say(MODELS, 200, &nothing_there());
    desk.client.click_named("Cancel Kokoro download");
    assert!(!desk.client.mentions(words));
    desk.client.wait(stopped);
    desk.client.wait(|app| app.read_aloud.offer.fresh());

    // Given up, it is no failure.
    desk.server.hold(DOWNLOAD);
    desk.client.click_named("Download Kokoro");
    assert!(desk.app().read_aloud.offer.requested(KOKORO));
    desk.server.say(MODELS, 200, &coming);
    desk.client
        .wait(|app| catalogue_says(app, Catalog::arriving));
    desk.server.say(MODELS, 200, &nothing_there());
    desk.server.paths();
    desk.client.click_named("Cancel Kokoro download");
    desk.server.say(DOWNLOAD, 500, &failed);
    desk.client.wait(stopped);
    assert_eq!(desk.app().read_aloud.offer.trouble, None);
    let cancelled = desk.server.paths();
    assert!(cancelled.contains(&cancel.to_owned()));
    assert_eq!(desk.setting(SETTING), chosen("local", &json!({})));
}

#[test]
fn a_model_there_is_chosen_or_deleted_once_asked() {
    let there = local(("installed", 0), "installed", "installed");
    let mut desk = reading(chosen("local", &json!({})), MODELS, &there);
    // Which one reads is this device's own: the server is not told.
    desk.client.click_named("Use Piper");
    let piper = chosen("local", &json!({"model": "piper"}));
    assert_eq!(desk.setting(SETTING), piper);
    desk.asked_no_voice();
    desk.client.click_named("Delete Kokoro");
    assert!(desk.client.shows("Delete Kokoro?"));
    desk.asked_no_voice();
    let gone = local(("downloadable", 0), "installed", "installed");
    desk.server.say("synthesis/local/models/remove", 200, &gone);
    desk.server.say(MODELS, 200, &gone);
    desk.client.click("Delete");
    let asked = desk.asked("synthesis/local/models/remove");
    assert_eq!(asked.json(), json!({"modelId": KOKORO}));
    desk.client.wait(|app| {
        let kokoro = |catalog: &Catalog| catalog.find(KOKORO).cloned();
        catalogue_says(app, |it| !kokoro(it).unwrap().install.unwrap().installed())
    });
    // The one that times the words.
    let failed = json!({"_tag": "EnvironmentInternalError"});
    desk.server
        .say("synthesis/local/models/remove", 500, &failed);
    desk.server.paths();
    desk.client.click_named("Delete the word timing model");
    desk.client.click("Delete");
    let asked = desk.asked("synthesis/local/models/remove");
    assert_eq!(asked.json(), json!({"modelId": WORD_TIMING}));
    desk.client
        .wait(|app| app.read_aloud.offer.trouble.is_some());
    assert!(desk.client.shows("Could not change the model. Try again."));
}

/// One used from the person's own file is let go of, and the words of a state to come are shown.
#[test]
fn a_model_of_ones_own_and_a_state_not_known() {
    let mut there = local(("installed", 0), "melting", "downloadable");
    there["models"][0]["install"]["linkedFrom"] = json!("/srv/voices/kokoro.onnx");
    let mut desk = reading(chosen("local", &json!({"model": KOKORO})), MODELS, &there);
    desk.client.click("Show all 2");
    assert!(
        desk.client
            .mentions("Using your file at /srv/voices/kokoro.onnx")
    );
    assert!(desk.client.mentions("The server says it is “melting”"));
    assert!(!desk.client.has_named("Download Piper"));
    desk.client
        .click_named("Stop using your Kokoro file; the file stays on disk");
    assert!(
        desk.client
            .shows("Workshop forgets it. Its file stays where it is.")
    );
}

#[test]
fn the_word_timing_model_says_what_it_is_for_and_is_downloaded() {
    let setting = chosen("elevenlabs", &json!({}));
    let mut offers = catalog();
    let own = nothing_there();
    offers["wordTimingModel"] = own["wordTimingModel"].clone();
    let mut desk = reading(setting.clone(), "synthesis/elevenlabs/models", &offers);
    assert!(
        desk.client
            .mentions("The model is for non-commercial use only.")
    );
    desk.client.click("Download 180 MB");
    assert_eq!(desk.asked(DOWNLOAD).json(), json!({"modelId": WORD_TIMING}));
    assert!(desk.client.shows("180 MB \u{b7} Starting download…"));
    offers["wordTimingModel"]["state"] = json!("installed");
    desk.server.say("synthesis/elevenlabs/models", 200, &offers);
    desk.server.say(DOWNLOAD, 200, &own);
    desk.client
        .wait(|app| catalogue_says(app, |it| it.word_timing.as_ref().unwrap().installed()));
    assert!(desk.client.has_named("Delete the word timing model"));
    assert_eq!(desk.setting(SETTING), setting);

    // It reads nothing by itself: the model that does is left as it was.
    let setting = chosen("local", &json!({"voice": "ff"}));
    let mut desk = reading(setting.clone(), MODELS, &own);
    desk.client.click("Download 180 MB");
    let there = local(("downloadable", 0), "downloadable", "installed");
    desk.server.say(MODELS, 200, &there);
    desk.server.say(DOWNLOAD, 200, &there);
    desk.client
        .wait(|app| catalogue_says(app, |it| it.word_timing.as_ref().unwrap().installed()));
    assert_eq!(desk.setting(SETTING), setting);
}

#[test]
fn what_the_server_refuses_is_said_and_asked_again_when_told_to() {
    let mut desk = tall(|desk| {
        desk.app().client_settings[SETTING] = chosen("local", &json!({}));
        desk.server.say(MODELS, 500, &json!({}));
    });
    desk.client
        .wait(|app| app.read_aloud.offer.trouble.is_some());
    assert!(desk.client.mentions("Could not load speech models."));
    desk.server.paths();
    desk.client.steps(20);
    desk.asked_no_voice();
    let mut asleep = nothing_there();
    asleep["error"] = json!("The voices need 2 GB of memory.");
    desk.server.say(MODELS, 200, &asleep);
    desk.client.click("Try again");
    desk.client.wait(offered);
    assert!(!desk.client.mentions("Could not load speech models."));
    assert!(desk.client.shows("The voices need 2 GB of memory."));
}

#[test]
fn what_another_client_chose_is_shown_and_kept() {
    let elsewhere = json!({"provider": "openrouter", "environmentId": "another", "model": "m"});
    let nowhere = |service: &str| json!({"provider": service, "environmentId": null});
    let cases = [
        (
            chosen("system", &json!({})),
            "System voices",
            "Not available here",
        ),
        (
            chosen("murmur-9", &json!({})),
            "murmur-9",
            "does not know “murmur-9”",
        ),
        (
            elsewhere,
            "Another server",
            "Another server was chosen to read your answers. Choose Workshop to hear them here.",
        ),
        (
            nowhere("elevenlabs"),
            "No server",
            "No server was chosen to read your answers. Choose Workshop to hear them here.",
        ),
        (
            nowhere("local"),
            "No server",
            "No server was chosen to read your answers. Choose Workshop to hear them here.",
        ),
    ];
    for (setting, label, about) in cases {
        let mut desk = tall(|desk| {
            desk.app().client_settings[SETTING] = setting.clone();
        });
        assert!(desk.client.shows(label), "{label}");
        assert!(desk.client.mentions(about), "{about}");
        assert!(!desk.client.shows("Preview"));
        desk.asked_no_voice();
        assert_eq!(desk.setting(SETTING), setting);
        desk.choose("Read-aloud provider", "Off");
        assert_eq!(desk.setting(SETTING)["provider"], "off");
    }
}

#[test]
fn a_server_that_does_not_read_shows_none_of_it() {
    let mut desk = Desk::new(TALL, ALL);
    desk.app().client_settings[SETTING] = chosen("local", &json!({}));
    desk.announce(json!({"voiceTranscription": true, "cloudVoiceTranscription": true}));
    desk.client.open(VOICE_PAGE);
    desk.settle();
    assert!(!desk.client.shows("Read aloud"));
    desk.asked_no_voice();
    let found = |desk: &mut Desk| {
        let found = desk.app().search_settings("tts");
        found.iter().any(|found| found.title == "Read aloud")
    };
    assert!(!found(&mut desk));
    assert!(found(&mut tall(|_| ())));
}

#[test]
fn a_client_without_the_right_changes_no_model() {
    let mut desk = Desk::new(TALL, &["orchestration:operate"]);
    desk.app().client_settings[SETTING] = chosen("local", &json!({}));
    desk.server.say(MODELS, 200, &nothing_there());
    desk.client.open(VOICE_PAGE);
    desk.client.wait(offered);
    desk.server.paths();
    desk.client.click_named("Download Kokoro");
    desk.client.click("Download 180 MB");
    desk.asked_no_voice();
    // Without that of asking for anything, it is told so.
    let mut desk = Desk::new(TALL, &["settings:write"]);
    desk.app().client_settings[SETTING] = chosen("local", &json!({}));
    desk.client.open(VOICE_PAGE);
    desk.client.steps(5);
    assert!(
        desk.client
            .mentions("does not have the orchestration:operate scope.")
    );
    desk.asked_no_voice();
}

#[test]
fn a_sample_is_heard_and_ends_with_the_page() {
    let mut desk = tall(|desk| {
        desk.app().client_settings[SETTING] = chosen("elevenlabs", &json!({"voice": "rachel"}));
        // It does not end under the test, however busy the machine is.
        says(&desk.server, SAMPLE, 5.0);
    });
    let machine = Machine::new("sample");
    desk.app().read_aloud.play_with(&machine);
    desk.client.wait(offered);
    desk.server.paths();
    desk.client.click("Play preview");
    assert!(desk.client.shows("Stop preview"));
    crate::ui::read_aloud::testing::until("the sound", || !machine.heard().is_empty());
    let asked: Vec<_> = std::iter::from_fn(|| Some(desk.server.next()))
        .take_while(|asked| !asked.path.starts_with("synthesis/audio"))
        .filter(|asked| asked.path.ends_with("stream"))
        .collect();
    assert_eq!(asked[0].json()["text"], SAMPLE);
    assert_eq!(asked[0].json()["voice"], "rachel");
    // It is not an answer: no bar, no error over the page.
    assert_eq!(desk.app().reading_bar_height(), 0.0);
    desk.client.open(0);
    desk.client.steps(2);
    let over = || machine.programs().1 == 0;
    crate::ui::read_aloud::testing::until("the end of the programs", over);
    assert!(!machine.has("over"));

    // Stopped by its button, and by another voice.
    desk.client.open(VOICE_PAGE);
    desk.client.wait(offered);
    desk.client.click("Play preview");
    desk.client.click("Stop preview");
    assert!(desk.client.shows("Play preview"));
    desk.client.click("Play preview");
    desk.choose("Read-aloud voice", "Default");
    assert!(desk.client.shows("Play preview"));

    // Refused, its row says why.
    let refusal = json!({"_tag": "SpeechSynthesisError", "provider": "elevenlabs",
        "reason": "missing-key"});
    desk.server
        .say("synthesis/elevenlabs/stream", 401, &refusal);
    desk.client.click("Play preview");
    desk.client
        .wait(|app| app.read_aloud.unread_sample.is_some());
    assert!(
        desk.client
            .shows("Add your ElevenLabs API key in Settings → Voice.")
    );
    assert_eq!(desk.client.toasts(), [""; 0]);
}

#[test]
fn another_server_is_asked_for_its_own() {
    let there = local(("installed", 0), "downloadable", "downloadable");
    let mut desk = reading(chosen("local", &json!({})), MODELS, &there);
    desk.server.hold(DOWNLOAD);
    desk.client.click_named("Download 180 MB");
    desk.app().forget_server();
    assert!(!offered(desk.app()) && !desk.app().read_aloud.offer.changing());
    // A lost connection leaves nothing to press.
    let mut desk = reading(chosen("local", &json!({})), MODELS, &there);
    desk.lose_connection();
    desk.client.steps(3);
    assert!(!desk.client.shows("Preview") && !offered(desk.app()));
}

#[test]
fn the_choice_is_there_the_next_time() {
    let setting = chosen("local", &json!({"later": {"kept": true}}));
    let folder = std::env::temp_dir().join(format!("pluto-voice-setting-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("client-settings.json");
    std::fs::write(&path, json!({ SETTING: setting }).to_string()).unwrap();
    let loaded = crate::ui::settings::load_client_settings(Some(&path));
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(loaded[SETTING], setting);
    // Restoring the defaults changes neither who hears the answers nor whether they are read.
    let mut desk = tall(|desk| desk.app().client_settings[SETTING] = setting.clone());
    desk.client.open(0);
    desk.app().client_settings["wordWrap"] = json!(false);
    desk.client.steps(2);
    desk.client.click("Restore device defaults");
    assert_eq!(desk.setting("wordWrap"), true);
    assert_eq!(desk.setting(SETTING), setting);
}

#[test]
fn the_keyboard_reaches_every_control_of_it() {
    let there = local(("installed", 0), "downloadable", "downloadable");
    let mut desk = reading(chosen("local", &json!({})), MODELS, &there);
    desk.client.click_named("Read-aloud provider");
    desk.client.press(Key::Escape);
    assert_eq!(
        desk.client.focused().as_deref(),
        Some("Read-aloud provider")
    );
    let expected = [
        "Show all 2",
        "Delete Kokoro",
        "Read-aloud voice",
        "Read-aloud speed",
        "Read-aloud language",
        "Download 180 MB",
        "Skip code blocks",
        "Play preview",
    ];
    assert_eq!(desk.client.tabs(expected.len()), expected);
}

/// Pictures of the section, as `pictures` takes those of the page.
#[test]
fn pictures_of_read_aloud() {
    let there = local(("installed", 0), "downloading", "downloadable");
    for size in [(1440.0, 1500.0), (720.0, 1700.0), (360.0, 2300.0)] {
        let shown = |setting: Value, path: &str, offers: &Value| {
            let mut desk = Desk::new(Vec2::from(size), ALL);
            desk.app().client_settings[SETTING] = setting;
            // The rows above it take the place of one.
            desk.app().client_settings["voiceDestination"] = json!("off");
            desk.server.say(path, 200, offers);
            desk.client.open(VOICE_PAGE);
            desk.settle();
            desk
        };
        let mut desk = shown(json!({}), MODELS, &there);
        desk.client.picture("read-aloud-off");
        desk.client.click_named("Read-aloud provider");
        desk.client.picture("read-aloud-providers");
        desk.client.click("ElevenLabs");
        desk.client.picture("read-aloud-key");
        let mut desk = shown(chosen("local", &json!({})), MODELS, &there);
        desk.client.wait(offered);
        desk.client.picture("read-aloud-local");
        let path = "synthesis/elevenlabs/models";
        let mut offers = catalog();
        offers["wordTimingModel"] = there["wordTimingModel"].clone();
        let mut desk = shown(chosen("elevenlabs", &json!({})), path, &offers);
        desk.client.wait(offered);
        desk.client.picture("read-aloud-cloud");
        let mut desk = shown(chosen("system", &json!({})), MODELS, &there);
        desk.client.picture("read-aloud-system");
    }
}
