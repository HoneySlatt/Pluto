//! The requests of dictation to the server's HTTP API (`/api/voice/…`, `environmentHttp.ts`), on
//! their caller's thread, which must not be the interface's.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{
    Keys, Model, OPENROUTER_MODEL, Place, Provider, Status, Vocabulary, Word, read_models,
    words_to_setting,
};
use crate::http::{Cancel, Patience};

/// The content type, and the bytes: they may hold a key or what was said.
pub(crate) type Body = (&'static str, Zeroizing<Vec<u8>>);

pub(crate) const JSON: &str = "application/json";
/// The models with their languages and figures are the longest answer, about 60 KB.
pub(crate) const LARGEST_ANSWER: u64 = 4 * 1024 * 1024;
/// `SPEECH_MAX_OPTIONS_BYTES`: the server reads no more before the sound.
const LARGEST_OPTIONS: usize = 300_000;
/// Set in the length of the options when the samples after them are 16-bit ones.
const PCM16: u32 = 0x8000_0000;
/// The longest transcript the clean-up takes, in UTF-16 units.
const LONGEST_TRANSCRIPT: usize = 100_000;
/// How much of the draft around the caret the clean-up is given, in characters each way.
const DRAFT_CONTEXT: usize = 1024;

/// A credential on its way to the server, where no text can show it.
#[derive(Clone, PartialEq)]
pub struct Key(Zeroizing<String>);

impl Key {
    /// The key typed, or why it cannot be one (`CloudSpeechApiKey`).
    pub fn new(typed: Zeroizing<String>) -> Result<Self, &'static str> {
        let key = Zeroizing::new(typed.trim().to_owned());
        if key.is_empty() {
            return Err("Enter an API key.");
        }
        let scheme = key.split_once("://").is_some_and(|(scheme, _)| {
            scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
        });
        if scheme {
            return Err("Enter an API key, not a URL or secret reference.");
        }
        if key.len() > 4096 || !key.chars().all(|c| c.is_ascii_graphic()) {
            return Err("An API key holds only letters, digits and signs, without spaces.");
        }
        Ok(Self(key))
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(…)")
    }
}

/// A recording: 16-bit little-endian samples, on one channel, [`super::SAMPLE_RATE`] a second.
/// Shared, not copied: a transcription that fails is sent again.
#[derive(Clone, PartialEq)]
pub struct Sound(pub Arc<Vec<u8>>);

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sound({} bytes)", self.0.len())
    }
}

/// What a recording is transcribed with (`SpeechTranscriptionOptions`).
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded {
    /// A language's code, or [`super::AUTOMATIC`]: the server then gives the model no language at
    /// all, and the model recognises it.
    pub language: String,
    pub translate: bool,
    pub vocabulary: Vocabulary,
    pub remove_fillers: bool,
    pub filter_silence: bool,
    /// The server reads 16-bit samples; an older one is sent them as 32-bit floats.
    pub pcm16: bool,
}

/// The draft around the transcript, which tells the clean-up what the words are about.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    text: String,
    /// In UTF-16 units, as JavaScript counts.
    selection: (usize, usize),
}

impl Draft {
    pub fn around(place: &Place) -> Self {
        let (start, end) = (place.selection.start, place.selection.end);
        let before = place.text.get(..start).unwrap_or_default();
        let selected = place.text.get(start..end).unwrap_or_default();
        let after = place.text.get(end..).unwrap_or_default();
        let cut = |text: &str| -> String { text.chars().take(DRAFT_CONTEXT).collect() };
        let skipped = before.chars().count().saturating_sub(DRAFT_CONTEXT);
        let before: String = before.chars().skip(skipped).collect();
        let selected = cut(selected);
        let units = |text: &str| text.encode_utf16().count();
        let selection = (units(&before), units(&before) + units(&selected));
        Self {
            text: [before, selected, cut(after)].concat(),
            selection,
        }
    }
}

/// A transcript for the text model to clean.
#[derive(Clone, Debug, PartialEq)]
pub struct Cleaning {
    pub transcript: String,
    pub draft: Draft,
    pub words: Vec<Word>,
    /// `speechPostProcessingPrompt`, as the setting has it.
    pub prompt: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    Status,
    Models,
    Keys,
    /// The models OpenRouter offers.
    CloudModels,
    /// Its answer comes once the whole model has: [`Call::Models`] tells how far it is.
    Download(String),
    CancelDownload(String),
    /// Transcribe with it from now on.
    Select(String),
    Remove(String),
    /// Without a key, the one the server holds is removed.
    SaveKey {
        provider: &'static Provider,
        key: Option<Key>,
    },
    Transcribe {
        sound: Sound,
        with: Recorded,
        /// A cloud service and OpenRouter's model, or the server's own model.
        cloud: Option<(&'static Provider, Option<String>)>,
    },
    CleanUp(Cleaning),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Status(Status),
    Models(Vec<Model>),
    Keys(Keys),
    /// Their ids and names.
    CloudModels(Vec<(String, String)>),
    Text(String),
    Done,
}

/// Why a call gave nothing, in words, and what can be done about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub reason: Reason,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    /// It may work the next time.
    Failed,
    /// The server is too old for this request.
    Missing,
    /// It is transcribing something else.
    Busy,
    /// It cannot transcribe, whatever is sent.
    Unavailable,
    /// The cloud service's key or model is wrong: the settings can mend it.
    Settings,
}

impl Failure {
    pub(crate) fn new(reason: Reason, message: impl Into<String>) -> Self {
        Self {
            reason,
            message: message.into(),
        }
    }
}

impl Call {
    /// The path after `/api/voice/`, and its query.
    fn path(&self) -> (String, Option<(&'static str, &str)>) {
        let path = match self {
            Self::Status => "status",
            Self::Models => "models",
            Self::Keys => "cloud/keys",
            Self::CloudModels => "cloud/openrouter/models",
            Self::Download(_) => "models/download",
            Self::CancelDownload(_) => "models/cancel",
            Self::Select(_) => "models/select",
            Self::Remove(_) => "models/remove",
            Self::SaveKey { provider, .. } => return (format!("cloud/{}/key", provider.id), None),
            Self::Transcribe { cloud: None, .. } => "transcribe",
            Self::Transcribe {
                cloud: Some((provider, model)),
                ..
            } => {
                let model = model.as_deref().map(|model| ("model", model));
                return (format!("cloud/{}/transcribe", provider.id), model);
            }
            Self::CleanUp(_) => "post-process",
        };
        (path.to_owned(), None)
    }

    /// What a POST sends; none for a GET.
    fn body(&self) -> Result<Option<Body>, Failure> {
        let body = match self {
            Self::Status | Self::Models | Self::Keys | Self::CloudModels => return Ok(None),
            Self::Download(id) | Self::CancelDownload(id) | Self::Select(id) | Self::Remove(id) => {
                json!({"modelId": id}).to_string().into_bytes()
            }
            Self::SaveKey { key: Some(key), .. } => key_body(key),
            Self::SaveKey { key: None, .. } => json!({"key": null}).to_string().into_bytes(),
            Self::Transcribe { sound, with, .. } => {
                let framed = framed(&sound.0, with).ok_or_else(|| {
                    Failure::new(Reason::Settings, "Your dictionary is too long to be sent.")
                })?;
                let body = Zeroizing::new(framed);
                return Ok(Some(("application/octet-stream", body)));
            }
            Self::CleanUp(cleaning) => cleaning.body().to_string().into_bytes(),
        };
        Ok(Some((JSON, Zeroizing::new(body))))
    }

    /// How long its answer may take: what T3 waits for each.
    fn patience(&self) -> Patience {
        let seconds = match self {
            Self::Download(_) | Self::Transcribe { cloud: None, .. } => 30 * 60,
            Self::Transcribe { cloud: Some(_), .. } => 130,
            Self::CleanUp(_) => 120,
            _ => 30,
        };
        Patience {
            time: Duration::from_secs(seconds),
            bytes: LARGEST_ANSWER,
        }
    }

    fn read(&self, answer: &[u8]) -> Option<Answer> {
        if let Self::SaveKey { .. } = self {
            return Some(Answer::Done);
        }
        let answer: Value = serde_json::from_slice(answer).ok()?;
        match self {
            Self::Status => Status::read(&answer).map(Answer::Status),
            Self::Models
            | Self::Download(_)
            | Self::CancelDownload(_)
            | Self::Select(_)
            | Self::Remove(_) => read_models(&answer).map(Answer::Models),
            Self::Keys => Keys::read(&answer).map(Answer::Keys),
            Self::CloudModels => {
                let models = answer["models"].as_array()?.iter();
                let models = models.filter_map(|model| {
                    let id = model["id"].as_str()?.to_owned();
                    let name = model["name"].as_str().unwrap_or(&id).to_owned();
                    Some((id, name))
                });
                Some(Answer::CloudModels(models.collect()))
            }
            Self::Transcribe { .. } | Self::CleanUp(_) => {
                Some(Answer::Text(answer["text"].as_str()?.to_owned()))
            }
            Self::SaveKey { .. } => Some(Answer::Done),
        }
    }
}

/// `{"key": …}`, written without a copy of the key left behind. The key holds printable ASCII
/// alone, of which only two signs are escaped.
fn key_body(key: &Key) -> Vec<u8> {
    let mut body = Vec::with_capacity(key.0.len() * 2 + 16);
    body.extend_from_slice(br#"{"key":""#);
    for byte in key.0.bytes() {
        if matches!(byte, b'"' | b'\\') {
            body.push(b'\\');
        }
        body.push(byte);
    }
    body.extend_from_slice(br#""}"#);
    body
}

impl Cleaning {
    fn body(&self) -> Value {
        json!({
            "options": {
                "speechCustomWords": words_to_setting(&self.words),
                "speechPostProcessingPrompt": self.prompt,
            },
            "transcript": self.transcript,
            "draft": {
                "text": self.draft.text,
                "selection": {"start": self.draft.selection.0, "end": self.draft.selection.1},
            },
        })
    }

    /// Whether the server takes one so long.
    pub fn fits(&self) -> bool {
        self.transcript.encode_utf16().count() <= LONGEST_TRANSCRIPT
    }
}

impl Recorded {
    pub(super) fn options(&self) -> Value {
        let mut options = json!({
            "speechLanguage": self.language,
            "speechTranslateToEnglish": self.translate,
            "speechCustomWords": words_to_setting(&self.vocabulary.words),
            "speechRemoveFillerWords": self.remove_fillers,
            "speechSilenceFiltering": self.filter_silence,
        });
        if !self.vocabulary.hints.is_empty() {
            options["speechHints"] = json!(self.vocabulary.hints);
        }
        options
    }
}

/// `encodeSpeechPcmRequest`: the length of the options, the options, then the samples. None when
/// the options are longer than the server reads.
pub(super) fn framed(sound: &[u8], with: &Recorded) -> Option<Vec<u8>> {
    let options = with.options().to_string();
    if options.len() > LARGEST_OPTIONS {
        return None;
    }
    let length = options.len() as u32 | if with.pcm16 { PCM16 } else { 0 };
    let samples = if with.pcm16 { 1 } else { 2 } * sound.len();
    let mut body = Vec::with_capacity(4 + options.len() + samples);
    body.extend_from_slice(&length.to_le_bytes());
    body.extend_from_slice(options.as_bytes());
    // A recorder stopped in the middle of a sample leaves half of it.
    let (whole, _) = sound.as_chunks::<2>();
    if with.pcm16 {
        body.extend_from_slice(whole.as_flattened());
    } else {
        for sample in whole {
            let sample = i16::from_le_bytes(*sample);
            body.extend_from_slice(&(f32::from(sample) / 32768.0).to_le_bytes());
        }
    }
    Some(body)
}

/// Makes `call` on `server` with the client's `token`, until `cancel` gives it up.
pub fn send(server: &str, token: &str, call: &Call, cancel: &Cancel) -> Result<Answer, Failure> {
    let (path, query) = call.path();
    let mut url = address(server, &path)?;
    if let Some((name, value)) = query {
        url.query_pairs_mut().append_pair(name, value);
    }
    let answer = ask(&url, token, call.body()?, call.patience(), cancel, refusal)?;
    call.read(&answer).ok_or_else(unreadable)
}

/// Where the server answers what is under `/api/voice/`.
pub(crate) fn address(server: &str, path: &str) -> Result<url::Url, Failure> {
    let mut url = crate::protocol::http_origin(server)
        .map_err(|message| Failure::new(Reason::Failed, message))?;
    url.set_path(&format!("/api/voice/{path}"));
    Ok(url)
}

/// What the server answers there, `refused` saying why when it does not.
pub(crate) fn ask(
    url: &url::Url,
    token: &str,
    body: Option<Body>,
    patience: Patience,
    cancel: &Cancel,
    refused: impl Fn(u16, &[u8]) -> Failure,
) -> Result<Vec<u8>, Failure> {
    let upload = body.as_ref().map(|(kind, body)| (*kind, body.as_slice()));
    let answer = crate::http::call(url, token, upload, patience, cancel);
    let (status, answer) = answer.map_err(|message| Failure::new(Reason::Failed, message))?;
    if (200..300).contains(&status) {
        Ok(answer)
    } else {
        Err(refused(status, &answer))
    }
}

pub(crate) fn unreadable() -> Failure {
    Failure::new(Reason::Failed, "The server's answer could not be read.")
}

/// The refusals of T3's `environmentHttp.ts` and `CloudSpeech.ts`, which the server sends as codes.
pub(crate) fn refusal(status: u16, answer: &[u8]) -> Failure {
    let error: Value = serde_json::from_slice(answer).unwrap_or_default();
    let text = |key: &str| error[key].as_str().filter(|text| !text.trim().is_empty());
    let reason = text("reason").unwrap_or("no reason given");
    match (text("_tag"), reason) {
        (Some("EnvironmentRequestInvalidError"), "speech_busy") => Failure::new(
            Reason::Busy,
            "Voice transcription is still finishing. Try again shortly.",
        ),
        (Some("EnvironmentRequestInvalidError"), "speech_unavailable") => {
            Failure::new(Reason::Unavailable, "Voice transcription is not available.")
        }
        (Some("EnvironmentRequestInvalidError"), "invalid_audio") => {
            Failure::new(Reason::Failed, "The server could not read this recording.")
        }
        (Some("EnvironmentRequestInvalidError"), _) => Failure::new(
            Reason::Failed,
            format!("The environment rejected the request ({reason})."),
        ),
        (Some("EnvironmentAuthInvalidError"), _) => Failure::new(
            Reason::Failed,
            "The environment rejected this client's credentials.",
        ),
        (Some("EnvironmentScopeRequiredError"), _) => {
            let scope = text("requiredPermission").or_else(|| text("requiredScope"));
            let scope = scope.unwrap_or("right");
            Failure::new(
                Reason::Failed,
                format!("This request needs the {scope} scope, which this client does not have."),
            )
        }
        (Some("CloudSpeechError"), _) => cloud_refusal(text("provider").unwrap_or("?"), reason),
        (Some("EnvironmentInternalError"), _) => Failure::new(
            Reason::Failed,
            text("detail").map_or_else(
                || format!("The environment failed to answer this request ({reason})."),
                str::to_owned,
            ),
        ),
        _ if status == 404 => {
            Failure::new(Reason::Missing, "This server is too old for voice input.")
        }
        // Said by a proxy, in a page of its own. Nothing but a recording is that large.
        _ if status == 413 => Failure::new(
            Reason::Failed,
            "This recording is too large for the server, or for a proxy in front of it.",
        ),
        _ => Failure::new(
            Reason::Failed,
            text("message").map_or_else(|| format!("The server answered {status}."), str::to_owned),
        ),
    }
}

/// `CloudSpeechError`'s messages.
fn cloud_refusal(provider: &str, reason: &str) -> Failure {
    let name = Provider::find(provider).map_or(provider, |provider| provider.company);
    let (kind, message) = match reason {
        "missing-key" => (
            Reason::Settings,
            format!("Add your {name} API key in Settings → Voice."),
        ),
        "unreadable-key" => (
            Reason::Settings,
            format!(
                "Couldn’t read the {name} API key. Unlock the vault on the selected environment or update the key in Settings → Voice. No audio was sent to {name}."
            ),
        ),
        "rejected-key" => (
            Reason::Settings,
            format!(
                "{name} rejected this API key. Check its permissions and billing in Settings → Voice."
            ),
        ),
        "model-unavailable" => (
            Reason::Settings,
            format!(
                "The chosen model isn’t available on {name}. Choose another model in Settings → Voice."
            ),
        ),
        "key-changed" => (
            Reason::Failed,
            format!("The {name} key changed before your recording was sent. Try again."),
        ),
        "rate-limit" => (
            Reason::Failed,
            format!("{name} reached a usage limit. Check the account's quota or try again later."),
        ),
        "unavailable" => (
            Reason::Failed,
            format!("{name} couldn’t transcribe this recording. Try again later."),
        ),
        other => (
            Reason::Failed,
            format!("{name} couldn’t transcribe this recording ({other})."),
        ),
    };
    Failure::new(kind, message)
}

/// The model a cloud service is asked for when none was chosen.
impl Provider {
    pub fn default_model(&self) -> Option<&'static str> {
        (self.id == super::OPENROUTER).then_some(OPENROUTER_MODEL)
    }
}
