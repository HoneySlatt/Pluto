use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::calls::{framed, refusal};
use super::language::codes;
use super::*;
use crate::http::Cancel;

const PARAKEET: &str = "handy-computer/parakeet-tdt-0.6b-v3-gguf";
const TURBO: &str = "handy-computer/whisper-large-v3-turbo-gguf";
const ENGLISH_ONLY: &str = "handy-computer/parakeet-unified-en-0.6b-gguf";
/// It knows several languages and cannot tell them apart.
const COHERE: &str = "handy-computer/cohere-transcribe-03-2026-gguf";
/// It tells five languages apart, as SenseVoice.
const FIVE: &str = "small/five";
/// As many as Voxtral tells apart.
const EIGHT: [&str; 8] = ["en", "fr", "de", "es", "it", "pt", "nl", "hi"];

fn model(id: &str, languages: &[&str], detects: bool, state: &str, active: bool) -> Value {
    json!({
        "id": id, "name": id, "description": "", "size": 739_508_576, "languages": languages,
        "accuracy": 0.9, "speed": 0.9, "recommended": id == ENGLISH_ONLY,
        "supportsStreaming": false, "supportsLanguageDetection": detects,
        "supportsTranslation": false, "active": active, "state": state,
    })
}

/// T3's catalogue in short: `active` is selected, those of `installed` are on the disk.
fn catalogue(active: &str, installed: &[&str]) -> Vec<Model> {
    let models = [
        (COHERE, &["en", "fr", "de"][..], false),
        (ENGLISH_ONLY, &["en"], false),
        (FIVE, &["zh", "en", "ja", "ko", "yue"], true),
        (TURBO, &["en", "fr", "de", "es", "it", "pt", "ja"], true),
        (PARAKEET, &["en", "fr", "de", "es", "it", "pt"], true),
    ];
    let models = models.map(|(id, languages, detects)| {
        let state = if installed.contains(&id) {
            "installed"
        } else {
            "downloadable"
        };
        model(id, languages, detects, state, id == active)
    });
    read_models(&json!({"models": models})).unwrap()
}

/// What is proposed: `use` or `download`, and the model.
fn proposed(models: &[Model], wish: &str, system: &[&str]) -> (&'static str, String) {
    let system: Vec<String> = system.iter().map(|code| (*code).to_owned()).collect();
    match propose(models, wish, &system) {
        Proposal::Ready => ("ready", String::new()),
        Proposal::Use(model) => ("use", model.id.clone()),
        Proposal::Download(model) => ("download", model.id.clone()),
        Proposal::Nothing => ("nothing", String::new()),
    }
}

#[test]
fn capabilities_are_those_the_server_announces() {
    let config = json!({"environment": {"capabilities": {
        "voiceTranscription": true, "cloudVoiceTranscription": false, "voicePcm16": true,
    }}});
    let read = Capabilities::read(&config);
    assert!(read.server && read.pcm16 && !read.cloud && read.any());
    // The server in daily use, older than dictation.
    for old in [
        json!({}),
        json!({"environment": {"capabilities": {"threadSettlement": true}}}),
        json!({"environment": {"capabilities": {"voiceTranscription": "yes"}}}),
    ] {
        assert!(!Capabilities::read(&old).any(), "{old}");
    }
}

#[test]
fn a_status_is_read_with_fields_missing_or_unknown() {
    let status = Status::read(&json!({"supported": false, "reason": "No AVX2."}));
    assert_eq!(status, Some(Status::Unsupported("No AVX2.".into())));
    let Some(Status::Supported(engine)) = Status::read(&json!({
        "supported": true, "state": "warming-up", "modelId": "a/b", "somethingNew": {"x": 1},
    })) else {
        panic!("not read");
    };
    assert_eq!(engine.state, EngineState::Unknown("warming-up".into()));
    assert_eq!((engine.model.as_str(), engine.detects), ("a/b", false));
    for malformed in [json!(null), json!([]), json!({"supported": true})] {
        assert_eq!(Status::read(&malformed), None, "{malformed}");
    }
}

#[test]
fn a_model_that_cannot_be_read_does_not_hide_the_others() {
    let answer = json!({"models": [
        {"name": "without an id", "state": "installed"},
        {"id": "a/b", "state": "defragmenting"},
        7,
        {"id": "c/d", "state": "downloading", "size": 1000, "downloaded": 1000.0},
    ]});
    let models = read_models(&answer).unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].state, ModelState::Unknown("defragmenting".into()));
    assert!(models[1].arriving() && !models[1].installed());
    // The last byte is not the end of the server's work.
    assert_eq!(models[1].percent(), 99);
    assert_eq!(read_models(&json!({"models": null})), None);
}

#[test]
fn a_size_is_written_as_t3_writes_it() {
    let sized = |size: u64| {
        let mut model = catalogue("", &[]).remove(0);
        model.size = size;
        model.size_label()
    };
    assert_eq!(sized(739_508_576), "705 MB");
    assert_eq!(sized(2_352_361_856), "2.2 GB");
    assert_eq!(sized(0), "0 MB");
}

#[test]
fn automatic_proposes_a_model_that_recognises_the_language() {
    // T3's default knows English alone: under Automatic it is never the one proposed, on an
    // English system neither.
    for system in [&["fr", "en"][..], &["en"], &[]] {
        let models = catalogue(ENGLISH_ONLY, &[]);
        let expected = ("download", PARAKEET.to_owned());
        assert_eq!(proposed(&models, AUTOMATIC, system), expected, "{system:?}");
        // Nor when it is already there.
        let models = catalogue(ENGLISH_ONLY, &[ENGLISH_ONLY]);
        assert_eq!(proposed(&models, AUTOMATIC, system), expected, "{system:?}");
    }
    // One that knows several languages and cannot tell them apart would write English.
    let models = catalogue(COHERE, &[COHERE]);
    assert_eq!(proposed(&models, AUTOMATIC, &["fr"]).1, PARAKEET);
    // A language Parakeet does not know.
    let models = catalogue(ENGLISH_ONLY, &[]);
    assert_eq!(proposed(&models, AUTOMATIC, &["ja"]).1, TURBO);
    // One no model knows does not leave the person without any.
    assert_eq!(proposed(&models, AUTOMATIC, &["tlh"]).1, PARAKEET);
    // One that detects, among languages that are not the person's.
    let models = catalogue("small/five", &["small/five"]);
    assert_eq!(proposed(&models, AUTOMATIC, &["fr", "en"]).1, PARAKEET);
    assert_eq!(proposed(&models, AUTOMATIC, &["ja"]).0, "ready");
}

#[test]
fn a_model_for_english_alone_is_proposed_when_english_is_chosen() {
    let models = catalogue(ENGLISH_ONLY, &[]);
    let expected = ("download", ENGLISH_ONLY.to_owned());
    assert_eq!(proposed(&models, "en", &["fr"]), expected);
    let models = catalogue(ENGLISH_ONLY, &[ENGLISH_ONLY]);
    assert_eq!(proposed(&models, "en", &["fr"]).0, "ready");
    assert_eq!(proposed(&models, "fr", &["fr"]).1, PARAKEET);
}

#[test]
fn changing_language_downloads_nothing_when_the_model_knows_both() {
    let models = catalogue(PARAKEET, &[PARAKEET]);
    for wish in [AUTOMATIC, "en", "fr", AUTOMATIC, "de"] {
        assert_eq!(proposed(&models, wish, &["fr", "en"]).0, "ready", "{wish}");
    }
    // One that is there already goes before a download, even the selected one's.
    let models = catalogue(ENGLISH_ONLY, &[TURBO]);
    let expected = ("use", TURBO.to_owned());
    for wish in [AUTOMATIC, "en", "fr"] {
        assert_eq!(proposed(&models, wish, &["fr"]), expected, "{wish}");
    }
}

#[test]
fn a_catalogue_without_the_known_models_still_proposes_one_that_fits() {
    let only = |models: &[Value]| read_models(&json!({"models": models})).unwrap();
    let models = only(&[model("x/any", &EIGHT, true, "downloadable", false)]);
    assert_eq!(proposed(&models, AUTOMATIC, &["fr"]).1, "x/any");
    let models = only(&[model(COHERE, &["en", "fr"], false, "downloadable", true)]);
    assert_eq!(proposed(&models, AUTOMATIC, &["fr"]).0, "nothing");
    assert_eq!(proposed(&models, "fr", &[]).1, COHERE);
    // A single language is not recognised among several, whatever the model says of itself.
    let models = only(&[model("x/one", &["en"], true, "installed", true)]);
    assert_eq!(proposed(&models, AUTOMATIC, &["en"]).0, "nothing");
    // What state it is in is not known: it is not offered.
    let models = only(&[model("x/any", &EIGHT, true, "moving", true)]);
    assert_eq!(proposed(&models, AUTOMATIC, &["fr"]).0, "nothing");
    assert_eq!(proposed(&[], AUTOMATIC, &["fr"]).0, "nothing");
}

#[test]
fn a_model_that_tells_few_languages_apart_is_never_proposed() {
    let parakeet = PARAKEET.to_owned();
    // The person's system is in English, which says nothing of the French they speak too.
    let models = catalogue(FIVE, &[FIVE]);
    assert_eq!(
        proposed(&models, AUTOMATIC, &["en"]),
        ("download", parakeet.clone())
    );
    assert_eq!(
        proposed(&models, AUTOMATIC, &[]),
        ("download", parakeet.clone())
    );
    // There but not selected, selected but not there, or the only one that knows the language.
    let models = catalogue(ENGLISH_ONLY, &[ENGLISH_ONLY, FIVE]);
    assert_eq!(
        proposed(&models, AUTOMATIC, &["en"]),
        ("download", parakeet.clone())
    );
    assert_eq!(proposed(&models, "ja", &["en"]).1, TURBO);
    let models = catalogue(FIVE, &[]);
    assert_eq!(proposed(&models, AUTOMATIC, &["ja"]).1, TURBO);
    assert_eq!(proposed(&models, "ja", &["ja"]).1, TURBO);
    assert_eq!(proposed(&models, AUTOMATIC, &["yue"]).1, PARAKEET);
    // Selected and there, it writes the language that was named.
    let models = catalogue(FIVE, &[FIVE]);
    assert_eq!(proposed(&models, "ja", &["en"]).0, "ready");

    let few = |languages: &[&str], detects: bool| {
        let languages: Vec<String> = languages.iter().map(|code| (*code).into()).collect();
        few_languages(&languages, detects)
    };
    let five = "Chinese, English, Japanese, Korean and Cantonese";
    assert_eq!(
        few(&["zh", "en", "ja", "ko", "yue"], true).as_deref(),
        Some(five)
    );
    assert_eq!(
        few(&["zh", "en"], true).as_deref(),
        Some("Chinese and English")
    );
    // Eight are as many as Voxtral's, French among them; one alone is not told apart.
    assert_eq!(few(&EIGHT, true), None);
    assert_eq!(few(&["en"], true), None);
    assert_eq!(few(&["zh", "en"], false), None);
}

#[test]
fn a_selected_model_that_will_do_needs_no_catalogue() {
    let engine = |languages: &[&str], detects: bool| {
        let status = json!({"supported": true, "modelId": "m", "state": "ready",
            "languages": languages, "supportsLanguageDetection": detects});
        let Some(Status::Supported(engine)) = Status::read(&status) else {
            panic!("{status}");
        };
        engine
    };
    // An English system says nothing of what else is spoken there, a Japanese one does.
    let five = engine(&["zh", "en", "ja", "ko", "yue"], true);
    assert!(!five.fits(AUTOMATIC, &["en".to_owned()]) && !five.fits(AUTOMATIC, &[]));
    assert!(five.fits(AUTOMATIC, &["ja".to_owned(), "en".to_owned()]));
    assert!(!five.fits(AUTOMATIC, &["ja".to_owned(), "fr".to_owned()]));
    assert!(five.fits("ja", &["en".to_owned()]));
    assert!(engine(&EIGHT, true).fits(AUTOMATIC, &["en".to_owned()]));

    let system = ["fr".to_owned(), "en".to_owned()];
    assert!(engine(&["en", "fr", "de"], true).fits(AUTOMATIC, &system));
    // One of the person's languages is missing: the others may do better.
    assert!(!engine(&["en", "de"], true).fits(AUTOMATIC, &system));
    assert!(!engine(&["en", "fr"], false).fits(AUTOMATIC, &system));
    assert!(!engine(&["en"], true).fits(AUTOMATIC, &["en".to_owned()]));
    assert!(engine(&["en"], false).fits("en", &system));
    assert!(engine(&["en", "fr"], false).fits("fr", &system));
    assert!(!engine(&["en"], false).fits("fr", &system));
}

#[test]
fn the_language_written_is_the_one_the_server_will_use() {
    let written =
        |languages: &[&str], detects, wish| effective(languages, detects, wish).to_owned();
    assert_eq!(written(&["en", "fr"], true, "fr"), "fr");
    assert_eq!(written(&["en", "fr"], true, AUTOMATIC), AUTOMATIC);
    assert_eq!(written(&["en", "fr"], true, "ja"), AUTOMATIC);
    assert_eq!(written(&["fr", "en"], false, AUTOMATIC), "en");
    assert_eq!(written(&["fr", "de"], false, AUTOMATIC), "fr");
    assert_eq!(written(&["en"], true, "fr"), "en");
    assert_eq!(written(&[], false, AUTOMATIC), AUTOMATIC);
}

#[test]
fn the_systems_languages_are_read_from_its_locale() {
    let read = |values: &[&str]| {
        let values: Vec<String> = values.iter().map(|value| (*value).to_owned()).collect();
        codes(&values)
    };
    assert_eq!(read(&["fr:en_GB", "", "", "fr_FR.UTF-8"]), ["fr", "en"]);
    assert_eq!(read(&["", "de-AT@euro"]), ["de"]);
    assert!(read(&["C.UTF-8", "POSIX", "", "."]).is_empty());
}

#[test]
fn a_language_has_a_name_or_keeps_its_code() {
    assert_eq!(language_name("fr"), "French");
    assert_eq!(language_name("af"), "Afrikaans");
    assert_eq!(language_name("zh"), "Chinese");
    assert_eq!(language_name("tlh"), "tlh");
    for code in CLOUD_LANGUAGES {
        assert_ne!(language_name(code), code);
    }
}

#[test]
fn the_destination_is_one_servers_own() {
    let cloud = Destination::Cloud {
        provider: Provider::find("openrouter").unwrap(),
        model: Some("some/model".into()),
    };
    let setting = cloud.setting("here").unwrap();
    assert_eq!(
        setting,
        json!({
            "kind": "cloud", "environmentId": "here", "provider": "openrouter",
            "model": "some/model",
        })
    );
    assert_eq!(Destination::read(&setting, "here"), cloud);
    // What was chosen on one server is no choice of another, for a service nor for its own model.
    assert_eq!(
        Destination::read(&setting, "elsewhere"),
        Destination::Elsewhere
    );
    let server = Destination::Server.setting("here").unwrap();
    assert_eq!(
        Destination::read(&server, "elsewhere"),
        Destination::Elsewhere
    );
    assert_eq!(Destination::Elsewhere.setting("here"), None);
    for destination in [Destination::Off, Destination::Server] {
        let setting = destination.setting("here").unwrap();
        assert_eq!(Destination::read(&setting, "here"), destination);
    }
    // Nothing was chosen yet: nobody is chosen instead.
    assert_eq!(Destination::read(&Value::Null, "here"), Destination::Unset);
    assert_eq!(Destination::Unset.setting("here"), None);
    for unknown in [
        json!({"kind": "cloud", "environmentId": "here", "provider": "newcomer"}),
        json!({"kind": "satellite"}),
        json!("sometimes"),
        json!(7),
    ] {
        let read = Destination::read(&unknown, "here");
        assert!(matches!(read, Destination::Unknown(_)), "{unknown}");
        assert_eq!(read.setting("here"), None);
    }
}

#[test]
fn a_disclosure_names_who_hears_the_recording() {
    for provider in &PROVIDERS {
        let said = provider.disclosure("Workshop");
        assert!(said.contains("Workshop") && said.contains(provider.company));
    }
}

fn words(list: &[(&str, &[&str])]) -> Vec<Word> {
    let words = list.iter().map(|(term, aliases)| Word {
        term: (*term).to_owned(),
        aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
    });
    words.collect()
}

#[test]
fn the_projects_spellings_win_and_none_is_said_twice() {
    let project = words(&[("Kubernetes", &["cubernetis"])]);
    let own = words(&[
        ("kubernetes", &["K8s"]),
        ("egui", &["EGUI", "Cubernetis", "e gooey"]),
        ("  ", &[]),
        (&"x".repeat(51), &[]),
    ]);
    let made = Vocabulary::new(&project, &own, &["Pluto  client", "EGUI", ""]);
    assert_eq!(
        made.words,
        words(&[("Kubernetes", &["cubernetis"]), ("egui", &["e gooey"])])
    );
    assert_eq!(made.hints, ["Pluto client"]);
    let many: Vec<Word> = (0..150)
        .flat_map(|n| words(&[(&format!("word {n}"), &[])]))
        .collect();
    assert_eq!(Vocabulary::new(&[], &many, &[]).words.len(), 100);
}

#[test]
fn words_are_added_together_or_not_at_all() {
    let mut dictionary = Vec::new();
    add_words(&mut dictionary, None, " egui , Wayland,\nPipe  Wire, ").unwrap();
    let terms: Vec<&str> = dictionary.iter().map(|word| word.term.as_str()).collect();
    assert_eq!(terms, ["egui", "Wayland", "Pipe Wire"]);
    add_words(&mut dictionary, Some(1), "way land").unwrap();
    assert_eq!(dictionary[1].aliases, ["way land"]);

    let before = dictionary.clone();
    for (of, refused, said) in [
        (None, "Rust, WAY LAND", "already"),
        (Some(0), "Egui", "already"),
        (Some(0), "a,b,c,d,e,f,g,h,i", "8 misspellings"),
    ] {
        let error = add_words(&mut dictionary, of, refused).unwrap_err();
        assert!(error.contains(said), "{error}");
        assert_eq!(dictionary, before);
    }
    let long = "é".repeat(51);
    assert!(add_words(&mut dictionary, None, &long).is_err());
    assert_eq!(read_words(&words_to_setting(&dictionary)), dictionary);
    assert!(read_words(&json!([{"aliases": []}, 3])).is_empty());
}

fn recorded(language: &str, pcm16: bool) -> Recorded {
    Recorded {
        language: language.to_owned(),
        translate: false,
        vocabulary: Vocabulary::default(),
        remove_fillers: true,
        filter_silence: true,
        pcm16,
    }
}

/// The options and the samples of a framed recording, as `decodeSpeechPcmRequest` splits them.
fn unframed(body: &[u8]) -> (u32, Value, &[u8]) {
    let length = u32::from_le_bytes(body[..4].try_into().unwrap());
    let end = 4 + (length & 0x7fff_ffff) as usize;
    let options = serde_json::from_slice(&body[4..end]).unwrap();
    (length & 0x8000_0000, options, &body[end..])
}

#[test]
fn a_recording_is_framed_as_the_server_reads_it() {
    let sound: Vec<u8> = [0i16, 16384, -32768]
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .chain([9]) // The first half of a sample the recorder did not finish.
        .collect();
    let mut with = recorded("fr", true);
    with.vocabulary = Vocabulary::new(&words(&[("egui", &["e gooey"])]), &[], &["Pluto"]);
    let body = framed(&sound, &with).unwrap();
    let (flag, options, samples) = unframed(&body);
    assert_eq!((flag, samples), (0x8000_0000, &sound[..6]));
    assert_eq!(
        options,
        json!({
            "speechLanguage": "fr", "speechTranslateToEnglish": false,
            "speechCustomWords": [{"term": "egui", "aliases": ["e gooey"]}],
            "speechHints": ["Pluto"], "speechRemoveFillerWords": true,
            "speechSilenceFiltering": true,
        })
    );
    // An older server reads floats.
    let body = framed(&sound, &recorded("fr", false)).unwrap();
    let (flag, _, samples) = unframed(&body);
    let (samples, rest) = samples.as_chunks::<4>();
    let floats: Vec<f32> = samples.iter().copied().map(f32::from_le_bytes).collect();
    assert_eq!((flag, floats, rest), (0, vec![0.0, 0.5, -1.0], &[][..]));
}

#[test]
fn automatic_forces_no_language_on_the_model() {
    let body = framed(&[0, 0], &recorded(AUTOMATIC, true)).unwrap();
    let options = unframed(&body).1;
    // The server drops this word before the model (`nativeSpeechLanguage`, `openRouterBody`…).
    assert_eq!(options["speechLanguage"], "auto");
    let named = options.to_string();
    for code in CLOUD_LANGUAGES {
        assert!(!named.contains(&format!("\"{code}\"")), "{code} in {named}");
    }
    // And that is what a model that detects is asked with, whichever languages it knows.
    let models = catalogue(PARAKEET, &[PARAKEET]);
    let parakeet = models.iter().find(|model| model.active).unwrap();
    assert_eq!(
        effective(&parakeet.languages, parakeet.detects, "auto"),
        "auto"
    );
}

#[test]
fn a_dictionary_too_long_for_the_server_is_not_sent() {
    let mut with = recorded(AUTOMATIC, true);
    with.vocabulary.hints = vec!["x".repeat(300_000)];
    assert_eq!(framed(&[0, 0], &with), None);
}

#[test]
fn a_transcript_goes_where_the_caret_was() {
    let put = |text: &str, at: std::ops::Range<usize>, now: &str, said: &str| {
        let place = Place {
            text: text.to_owned(),
            selection: at,
        };
        commit(&place, now, said, AUTOMATIC).map(|commit| commit.text)
    };
    let same = |text: &str, at: std::ops::Range<usize>, said: &str| {
        put(text, at, text, said).unwrap_or_default()
    };
    assert_eq!(same("", 0..0, " Bonjour. "), "Bonjour.");
    assert_eq!(same("Fix the", 7..7, "tests"), "Fix the tests");
    assert_eq!(same("Fix the ", 8..8, "tests"), "Fix the tests");
    assert_eq!(same("the tests", 0..0, "Fix"), "Fix the tests");
    assert_eq!(same("Fix the bug", 8..11, "tests"), "Fix the tests");
    // In the middle of a word, or against a sign that opens: nothing is added.
    assert_eq!(same("unable", 2..2, "believ"), "unbelievable");
    assert_eq!(same("see (", 5..5, "below"), "see (below");
    assert_eq!(
        same("Voilà.", "Voilà.".len().."Voilà.".len(), "Oui"),
        "Voilà. Oui"
    );
    // Chinese puts no spaces between words.
    assert_eq!(same("你好", 6..6, "世界"), "你好世界");
    assert_eq!(put("a", 1..1, "a", " \n "), None);

    // Written meanwhile before the place, after it, and at it.
    assert_eq!(
        put("one two", 3..3, "zero one two", "and").unwrap(),
        "zero one and two"
    );
    assert_eq!(
        put("one two", 3..3, "one two three", "and").unwrap(),
        "one and two three"
    );
    assert_eq!(
        put("one", 3..3, "one more", "thing").unwrap(),
        "one more thing"
    );
    // What was selected is no longer replaced, and what was written stays.
    assert_eq!(
        put("fix this bug", 4..8, "please fix this bug", "that").unwrap(),
        "please fix this that bug"
    );
    // Everything was erased, or sent.
    assert_eq!(put("fix this bug", 12..12, "", "now").unwrap(), "now");
    // A place outside the text, or inside a letter, does not panic.
    assert_eq!(put("é", 1..1, "é", "x").unwrap(), "x é");
    assert_eq!(put("é", 1..9, "ê", "x").unwrap(), "ê x");
}

#[test]
fn the_caret_goes_after_what_was_said() {
    let place = Place {
        text: "Fix the".into(),
        selection: 7..7,
    };
    let done = commit(&place, "Fix the", "tests", "en").unwrap();
    assert_eq!(done.inserted, 7..13);
    // French quotes hug their words with a no-break space.
    let quoted = "Il dit «\u{a0}oui\u{a0}»";
    let place = Place {
        text: quoted.into(),
        selection: quoted.len()..quoted.len(),
    };
    let done = commit(&place, quoted, "puis", "fr").unwrap();
    assert_eq!(done.text, format!("{quoted} puis"));
}

#[test]
fn the_draft_around_a_transcript_is_cut_and_counted_as_the_server_counts() {
    let text = format!("{}😀sel{}", "a".repeat(2000), "z".repeat(2000));
    let start = 2000 + "😀".len();
    let place = Place {
        text,
        selection: start..start + 3,
    };
    let call = Call::CleanUp(Cleaning {
        transcript: "hum hello".into(),
        draft: Draft::around(&place),
        words: words(&[("egui", &[])]),
        prompt: json!({"mode": "default", "customInstructions": ""}),
    });
    let server = Server::start("200 OK", r#"{"text":"Hello"}"#);
    assert_eq!(server.send(&call), Ok(Answer::Text("Hello".into())));
    let asked = server.asked();
    assert_eq!(asked.line, "POST /api/voice/post-process HTTP/1.1");
    let body: Value = serde_json::from_slice(&asked.body).unwrap();
    assert_eq!(body["transcript"], "hum hello");
    assert_eq!(
        body["options"],
        json!({
            "speechCustomWords": [{"term": "egui", "aliases": []}],
            "speechPostProcessingPrompt": {"mode": "default", "customInstructions": ""},
        })
    );
    // 1,023 letters, and an emoji of two units.
    assert_eq!(
        body["draft"]["selection"],
        json!({"start": 1025, "end": 1028})
    );
    let around = body["draft"]["text"].as_str().unwrap();
    assert_eq!(around.chars().count(), 1024 + 3 + 1024);
}

/// A server that answers one request as told, and keeps it.
struct Server {
    address: String,
    asked: std::sync::mpsc::Receiver<Asked>,
}

struct Asked {
    line: String,
    head: String,
    body: Vec<u8>,
}

impl Server {
    fn start(status: &'static str, answer: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (sender, asked) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut received = Vec::new();
            let mut buffer = [0; 65536];
            let whole = loop {
                let read = stream.read(&mut buffer).unwrap();
                if read == 0 {
                    return;
                }
                received.extend_from_slice(&buffer[..read]);
                let Some(end) = received.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let head = String::from_utf8(received[..end].to_vec()).unwrap();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .map_or(0, |length| length.parse().unwrap());
                if received.len() >= end + 4 + length {
                    break Asked {
                        line: head.lines().next().unwrap().to_owned(),
                        head,
                        body: received[end + 4..].to_vec(),
                    };
                }
            };
            sender.send(whole).unwrap();
            let length = answer.len();
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\r\n{answer}"
            );
        });
        Self { address, asked }
    }

    fn send(&self, call: &Call) -> Result<Answer, Failure> {
        send(&self.address, "the token", call, &Cancel::default())
    }

    fn asked(&self) -> Asked {
        self.asked.recv_timeout(Duration::from_secs(5)).unwrap()
    }
}

#[test]
fn each_call_asks_what_the_server_expects() {
    let openrouter = Provider::find("openrouter").unwrap();
    let xai = Provider::find("xai").unwrap();
    let key = Key::new(Zeroizing::new(" sk-\"a\\b ".into())).unwrap();
    let models = r#"{"models":[]}"#;
    let one = |body: &str| body.to_owned();
    let calls = [
        (Call::Models, "GET /api/voice/models", String::new(), models),
        (
            Call::Keys,
            "GET /api/voice/cloud/keys",
            String::new(),
            r#"{"openai":true}"#,
        ),
        (
            Call::CloudModels,
            "GET /api/voice/cloud/openrouter/models",
            String::new(),
            models,
        ),
        (
            Call::Download("a/b".into()),
            "POST /api/voice/models/download",
            one(r#"{"modelId":"a/b"}"#),
            models,
        ),
        (
            Call::CancelDownload("a/b".into()),
            "POST /api/voice/models/cancel",
            one(r#"{"modelId":"a/b"}"#),
            models,
        ),
        (
            Call::Select("a/b".into()),
            "POST /api/voice/models/select",
            one(r#"{"modelId":"a/b"}"#),
            models,
        ),
        (
            Call::Remove("a/b".into()),
            "POST /api/voice/models/remove",
            one(r#"{"modelId":"a/b"}"#),
            models,
        ),
        (
            Call::SaveKey {
                provider: xai,
                key: Some(key),
            },
            "POST /api/voice/cloud/xai/key",
            one(r#"{"key":"sk-\"a\\b"}"#),
            "",
        ),
        (
            Call::SaveKey {
                provider: openrouter,
                key: None,
            },
            "POST /api/voice/cloud/openrouter/key",
            one(r#"{"key":null}"#),
            "",
        ),
    ];
    for (call, line, body, answer) in calls {
        let server = Server::start("200 OK", answer);
        server.send(&call).unwrap_or_else(|failure| {
            panic!("{call:?}: {failure:?}");
        });
        let asked = server.asked();
        assert_eq!(asked.line, format!("{line} HTTP/1.1"));
        assert_eq!(String::from_utf8(asked.body).unwrap(), body, "{call:?}");
        assert!(asked.head.contains("Authorization: Bearer the token\r\n"));
        assert_eq!(
            asked.head.contains("Content-Type: application/json"),
            !body.is_empty()
        );
    }
}

#[test]
fn a_recording_goes_to_the_server_or_to_the_service_chosen() {
    let sound = Sound(Arc::new(vec![1, 2, 3, 4]));
    let openrouter = Provider::find("openrouter").unwrap();
    let openai = Provider::find("openai").unwrap();
    for (cloud, path) in [
        (None, "/api/voice/transcribe"),
        (Some((openai, None)), "/api/voice/cloud/openai/transcribe"),
        (
            Some((openrouter, Some("openai/whisper &co".to_owned()))),
            "/api/voice/cloud/openrouter/transcribe?model=openai%2Fwhisper+%26co",
        ),
    ] {
        let call = Call::Transcribe {
            sound: sound.clone(),
            with: recorded(AUTOMATIC, true),
            cloud,
        };
        let server = Server::start("200 OK", r#"{"text":" Bonjour "}"#);
        assert_eq!(server.send(&call), Ok(Answer::Text(" Bonjour ".into())));
        let asked = server.asked();
        assert_eq!(asked.line, format!("POST {path} HTTP/1.1"));
        assert!(
            asked
                .head
                .contains("Content-Type: application/octet-stream")
        );
        let (_, options, samples) = unframed(&asked.body);
        assert_eq!(options["speechLanguage"], "auto");
        assert_eq!(samples, [1, 2, 3, 4]);
    }
}

#[test]
fn a_refusal_says_what_can_be_done() {
    let said = |status: u16, answer: Value| refusal(status, answer.to_string().as_bytes());
    let invalid = |reason: &str| {
        said(
            400,
            json!({"_tag": "EnvironmentRequestInvalidError", "reason": reason}),
        )
    };
    assert_eq!(invalid("speech_busy").reason, Reason::Busy);
    assert_eq!(invalid("speech_unavailable").reason, Reason::Unavailable);
    assert!(invalid("a_new_one").message.contains("a_new_one"));
    let scope = said(
        403,
        json!({"_tag": "EnvironmentScopeRequiredError", "requiredScope": "settings:write"}),
    );
    assert!(scope.message.contains("settings:write"));
    let cloud = |reason: &str| {
        said(
            422,
            json!({"_tag": "CloudSpeechError", "provider": "xai", "reason": reason}),
        )
    };
    assert_eq!(cloud("missing-key").reason, Reason::Settings);
    assert_eq!(
        cloud("missing-key").message,
        "Add your xAI API key in Settings → Voice."
    );
    assert_eq!(cloud("rate-limit").reason, Reason::Failed);
    assert!(cloud("on-strike").message.contains("on-strike"));
    // A server without the page answers with no JSON at all.
    assert_eq!(refusal(404, b"Not found").reason, Reason::Missing);
    assert_eq!(refusal(502, b"").message, "The server answered 502.");
    // A proxy says it in its own page.
    let large = refusal(413, b"<html>413 Request Entity Too Large</html>");
    assert!(large.message.contains("too large"), "{}", large.message);
}

#[test]
fn an_answer_that_cannot_be_read_is_a_failure() {
    for answer in ["", "[]", r#"{"text":7}"#, r#"{"text":"cut"#] {
        let server = Server::start("200 OK", answer);
        let call = Call::Transcribe {
            sound: Sound(Arc::new(vec![0, 0])),
            with: recorded(AUTOMATIC, true),
            cloud: None,
        };
        assert_eq!(server.send(&call).unwrap_err().reason, Reason::Failed);
    }
}

#[test]
fn a_key_is_checked_and_never_shown() {
    let refused = |typed: &str| Key::new(Zeroizing::new(typed.into())).unwrap_err();
    assert!(refused("  ").contains("Enter an API key"));
    assert!(refused("op://vault/item").contains("not a URL"));
    assert!(refused("two words").contains("without spaces"));
    assert!(refused("clé").contains("letters"));
    assert!(refused(&"x".repeat(4097)).contains("letters"));
    let call = Call::SaveKey {
        provider: Provider::find("openai").unwrap(),
        key: Some(Key::new(Zeroizing::new("sk-secret".into())).unwrap()),
    };
    assert!(!format!("{call:?}").contains("secret"));
}

#[test]
fn a_redirect_is_not_followed() {
    let elsewhere = TcpListener::bind("127.0.0.1:0").unwrap();
    elsewhere.set_nonblocking(true).unwrap();
    let to = format!("http://{}/", elsewhere.local_addr().unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]);
        let _ = write!(stream, "HTTP/1.1 307 Temporary\r\nLocation: {to}\r\n\r\n");
    });
    let failure = send(&address, "the token", &Call::Models, &Cancel::default()).unwrap_err();
    assert_eq!(failure.message, "The server answered 307.");
    assert!(elsewhere.accept().is_err(), "the token went elsewhere");
}

#[test]
fn giving_up_a_request_closes_it_at_once() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let cancel = Cancel::default();
    let waiting = cancel.clone();
    let (sender, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let call = Call::Transcribe {
            sound: Sound(Arc::new(vec![0; 64])),
            with: recorded(AUTOMATIC, true),
            cloud: None,
        };
        let _ = sender.send(send(&address, "", &call, &waiting));
    });
    // The server has read the request and says nothing.
    let (mut stream, _) = listener.accept().unwrap();
    let mut received = Vec::new();
    while !received.windows(14).any(|w| w == b"speechLanguage") {
        let mut buffer = [0; 4096];
        let read = stream.read(&mut buffer).unwrap();
        received.extend_from_slice(&buffer[..read]);
    }
    cancel.cancel();
    let answer = answer.recv_timeout(Duration::from_secs(5));
    assert!(answer.expect("an end at once").is_err());
    // The server learns of it: its connection ends.
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    assert!(stream.read_to_end(&mut received).is_ok());

    // One given up before it began sends nothing.
    let server = Server::start("200 OK", r#"{"models":[]}"#);
    assert!(send(&server.address, "", &Call::Models, &cancel).is_err());
    assert!(
        server
            .asked
            .recv_timeout(Duration::from_millis(200))
            .is_err()
    );
}
