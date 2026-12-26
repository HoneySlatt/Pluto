//! The setting, the requests as the server reads them, and what it may answer.

use super::super::calls::refused;
use super::*;

const SERVER: &str = "e1";

#[test]
fn the_setting_is_read_field_by_field() {
    let unset = Settings::read(&Value::Null);
    assert_eq!(
        unset,
        Settings {
            service: Service::Off,
            environment: None,
            model: String::new(),
            voice: String::new(),
            speed: 1.0,
            language: "auto".into(),
            skip_code: true,
        }
    );
    // Whatever is wrong in it, the rest counts.
    let odd = json!({"provider": "local", "environmentId": 3, "model": [], "speed": "fast",
        "language": "", "skipCodeBlocks": "no", "voice": " af_heart "});
    let read = Settings::read(&odd);
    assert_eq!(read.service, Service::Local);
    assert_eq!((read.voice.as_str(), read.speed), ("af_heart", 1.0));
    assert_eq!((read.language.as_str(), read.skip_code), ("auto", true));
    for (speed, taken) in [(0.1, 0.7), (9.0, 1.5), (1.25, 1.25)] {
        assert_eq!(Settings::read(&json!({"speed": speed})).speed, taken);
    }
    let service = |id: &str| Settings::read(&json!({"provider": id})).service;
    assert_eq!(service("system"), Service::System);
    assert_eq!(service("xai").label(), "Grok TTS");
    assert_eq!(service("elevenlabs").label(), "ElevenLabs");
    // Withdrawn by T3, and not come yet.
    assert_eq!(
        (service("openai"), service("chatgpt")),
        (Service::Off, Service::Off)
    );
    assert_eq!(service("future"), Service::Unknown("future".into()));
    assert!(!service("future").on_the_server() && !service("system").on_the_server());
    let cloud: Vec<_> = cloud().map(|provider| provider.id).collect();
    assert_eq!(cloud, ["xai", "openrouter", "elevenlabs"]);
}

#[test]
fn a_change_keeps_what_is_not_known_here() {
    let setting = json!({"provider": "future", "speed": 1.25, "backgroundPlayback": false,
        "pitch": {"semitones": 2}});
    let changed = Settings::changed(&setting, &json!({"skipCodeBlocks": false}));
    let expected = json!({"provider": "future", "environmentId": null, "model": "", "voice": "",
        "speed": 1.25, "language": "auto", "skipCodeBlocks": false, "backgroundPlayback": false,
        "pitch": {"semitones": 2}});
    assert_eq!(changed, expected);
    // What cannot be read as a setting makes room for one.
    let changed = Settings::changed(&json!("off"), &Settings::choosing(&Service::Local, SERVER));
    assert_eq!(changed["provider"], "local");
    assert_eq!(changed["environmentId"], SERVER);
    let mine = json!({"provider": "xai", "environmentId": SERVER, "model": "m", "voice": "v"});
    let off = Settings::changed(&mine, &Settings::choosing(&Service::Off, SERVER));
    assert_eq!(off["environmentId"], Value::Null);
    assert_eq!((&off["model"], &off["voice"]), (&json!(""), &json!("")));
}

#[test]
fn only_a_server_that_reads_aloud_is_asked_to() {
    let config = |capabilities: Value| json!({"environment": {"capabilities": capabilities}});
    assert!(offered(&config(json!({"voicePcm16": true}))));
    let older = json!({"voiceTranscription": true, "cloudVoiceTranscription": true});
    assert!(!offered(&config(older)) && !offered(&Value::Null));
}

fn catalog(answer: &Value) -> Option<Catalog> {
    let answer = answer.to_string();
    match Call::Catalog(Service::Local).read(answer.as_bytes())? {
        Answer::Catalog(catalog) => Some(catalog),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_catalogue_is_read_whatever_it_lacks() {
    let read = catalog(&json!({
        "defaultModel": "kokoro", "apiKeyProvider": null, "supportsModelSelection": true,
        "supportsVoiceSelection": true, "speedAppliedByProvider": true, "wordTimings": "someday",
        "wordTimingModel": {"state": "downloadable", "size": 330_000_000},
        "models": [
            {"id": "kokoro", "name": "Kokoro", "description": "Small.", "voices": ["a", "b"],
                "voiceNames": {"a": "Alloy"}, "languages": ["en", "fr"], "recommended": true,
                "install": {"state": "installed", "size": 90_000_000, "linkedFrom": "/m.onnx"}},
            {"id": "piper", "voices": [], "speedAppliedByProvider": false,
                "install": {"state": "downloading", "size": 200, "downloaded": 50}},
            {"id": "late", "voices": ["x", 3], "install": {"state": "thawing", "size": 1}},
            {"name": "no id"}, {"id": ""}, null,
        ],
    }))
    .unwrap();
    let ids: Vec<_> = read.models.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(ids, ["kokoro", "piper", "late"]);
    assert_eq!(read.model(""), "kokoro");
    assert_eq!(read.model("piper"), "piper");
    let kokoro = read.find("kokoro").unwrap();
    let voices = [("a", "Alloy"), ("b", "b")].map(|(id, name)| (id.into(), name.into()));
    assert_eq!(kokoro.voices, voices);
    let installed = kokoro.install.as_ref().unwrap();
    assert!(installed.installed() && installed.linked_from.is_some());
    assert_eq!(installed.size_label(), "86 MB");
    // Its own word for it, else the service's.
    assert!(read.speeds_up("kokoro") && !read.speeds_up("piper") && read.speeds_up("?"));
    let piper = read.find("piper").unwrap();
    assert_eq!(piper.name, "piper");
    assert_eq!(piper.install.as_ref().unwrap().percent(), 25);
    assert!(read.arriving());
    let late = &read.find("late").unwrap().install.as_ref().unwrap().state;
    assert_eq!(*late, ModelState::Unknown("thawing".into()));

    let bare = catalog(&json!({"models": [], "error": "No engine for this machine."})).unwrap();
    assert_eq!(bare.error.as_deref(), Some("No engine for this machine."));
    assert!(!bare.models_offered && bare.word_timing.is_none() && !bare.arriving());
    for malformed in [json!(null), json!({"models": 3}), json!([])] {
        assert_eq!(catalog(&malformed), None);
    }
}

#[test]
fn each_request_is_what_the_server_reads() {
    let request = |from| Request {
        text: "Hello.".into(),
        model: "m".into(),
        voice: String::new(),
        speed: 1.25,
        language: "auto".into(),
        from,
    };
    let xai = Service::Cloud(cloud().next().unwrap());
    let token = match Call::Start(xai.clone(), request(0)).read(br#"{"token": "t-1"}"#) {
        Some(Answer::Sound(token)) => token,
        other => panic!("{other:?}"),
    };
    let formulas = vec![("a/b".to_owned(), true)];
    for (call, body) in [
        (Call::Catalog(xai.clone()), Value::Null),
        (Call::Prepare(String::new()), json!({"model": ""})),
        (
            Call::Start(xai.clone(), request(0)),
            json!({"text": "Hello.", "model": "m", "voice": "", "speed": 1.25,
                "language": "auto"}),
        ),
        (
            Call::Start(xai.clone(), request(3)),
            json!({"text": "Hello.", "model": "m", "voice": "", "speed": 1.25,
                "language": "auto", "from": 3}),
        ),
        (
            Call::Timings {
                sound: token.clone(),
                after: 4,
            },
            json!({"token": "t-1", "after": 4}),
        ),
        (
            Call::Math {
                formulas,
                language: "fr".into(),
            },
            json!({"formulas": [{"tex": "a/b", "display": true}], "language": "fr"}),
        ),
        (
            Call::Download("kokoro".into()),
            json!({"modelId": "kokoro"}),
        ),
        (
            Call::CancelDownload("kokoro".into()),
            json!({"modelId": "kokoro"}),
        ),
        (
            Call::Remove(WORD_TIMING.into()),
            json!({"modelId": "word-timing"}),
        ),
    ] {
        assert_eq!(call.body().unwrap_or_default(), body, "{call:?}");
        // Neither the token nor the answer's words are in what a log could take.
        let shown = format!("{call:?}");
        assert!(
            !shown.contains("t-1") && !shown.contains("Hello"),
            "{shown}"
        );
    }
    // The server refuses more, and would say the words of none.
    let many = vec![("x".to_owned(), false); 1200];
    let call = Call::Math {
        formulas: many,
        language: "en".into(),
    };
    assert_eq!(
        call.body().unwrap()["formulas"].as_array().unwrap().len(),
        1000
    );
    let words = call.read(br#"{"words": ["x squared", null]}"#);
    assert_eq!(
        words,
        Some(Answer::Words(vec![Some("x squared".into()), None]))
    );
    assert_eq!(Call::Prepare(String::new()).read(b""), Some(Answer::Done));
    let start = Call::Start(xai, request(0));
    for malformed in [&b"{}"[..], b"", br#"{"token": ""}"#, br#"{"token": 3}"#] {
        assert_eq!(start.read(malformed), None);
    }
}

#[test]
fn a_refusal_says_what_t3_says() {
    let start = Call::Catalog(Service::Local);
    let refused = |status: u16, error: Value| -> Failure {
        refused(&start, status, error.to_string().as_bytes())
    };
    let speech = |provider: &str, reason: &str| {
        let error = json!({"_tag": "SpeechSynthesisError", "provider": provider, "reason": reason});
        refused(422, error)
    };
    for (reason, kind, words) in [
        (
            "missing-key",
            Reason::Settings,
            "Add your Grok TTS API key in Settings → Voice.",
        ),
        (
            "unreadable-key",
            Reason::Settings,
            "Unlock the API key vault on the selected environment. No text was sent to Grok TTS.",
        ),
        (
            "key-changed",
            Reason::Failed,
            "The Grok TTS API key changed. Start reading again.",
        ),
        (
            "rejected-key",
            Reason::Settings,
            "Grok TTS rejected the API key. Check its permissions and billing.",
        ),
        (
            "rate-limit",
            Reason::Failed,
            "Grok TTS reached a usage limit. Try again later.",
        ),
        (
            "model-unavailable",
            Reason::Settings,
            "Choose an available Grok TTS speech model in Settings → Voice.",
        ),
        (
            "missing-model",
            Reason::Settings,
            "Download a local speech model in Settings → Voice.",
        ),
        (
            "unavailable",
            Reason::Failed,
            "Grok TTS could not generate speech. Try again later.",
        ),
        (
            "melted",
            Reason::Failed,
            "Grok TTS could not generate speech (melted).",
        ),
    ] {
        let failure = speech("xai", reason);
        assert_eq!((failure.reason, failure.message.as_str()), (kind, words));
    }
    assert!(
        speech("future", "unavailable")
            .message
            .starts_with("future could")
    );
    let invalid = |reason: &str| {
        refused(
            400,
            json!({"_tag": "EnvironmentRequestInvalidError", "reason": reason}),
        )
    };
    let busy = invalid("speech_busy");
    assert_eq!(busy.reason, Reason::Busy);
    assert!(busy.message.starts_with("Only one model can be downloaded"));
    assert_eq!(invalid("speech_unavailable").reason, Reason::Unavailable);
    let scope = json!({"_tag": "EnvironmentScopeRequiredError",
        "requiredPermission": "settings:write"});
    assert!(refused(403, scope).message.contains("settings:write scope"));
    assert_eq!(refused(404, json!(null)).reason, Reason::Missing);
    assert_eq!(
        refused(500, json!("<html>")).message,
        "The server answered 500."
    );
}
