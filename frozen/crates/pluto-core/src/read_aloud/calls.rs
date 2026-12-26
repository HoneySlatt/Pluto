//! The requests of read aloud to the server's HTTP API (`/api/voice/synthesis/…`), on their
//! caller's thread, which must not be the interface's.

use std::time::Duration;

use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{Catalog, Formula, Report, Service};
use crate::http::{Cancel, Cut, Patience, stream};
use crate::voice::calls::{JSON, LARGEST_ANSWER, address, ask, refusal, unreadable};
use crate::voice::{Failure, Reason};

/// The most formulas one request may hold: the others are read as they are written.
const MOST_FORMULAS: usize = 1000;
/// Between two pieces of the sound. The server lets a service think for as long before its first.
const QUIET: Duration = Duration::from_secs(130);

/// What gives the sound that was asked for, and nothing else, for a few minutes: whoever has it can
/// listen. No text shows it.
#[derive(Clone, PartialEq)]
pub struct Token(Zeroizing<String>);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(…)")
    }
}

/// A text to read (`SpeechSynthesisRequest`).
#[derive(Clone, PartialEq)]
pub struct Request {
    pub text: String,
    pub model: String,
    pub voice: String,
    pub speed: f64,
    pub language: String,
    /// The sound starts there, in UTF-16 units: what comes before is said to nobody, for the voice
    /// to know the sentence.
    pub from: usize,
}

impl std::fmt::Debug for Request {
    /// Without the text, which is an answer's.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Request({} bytes)", self.text.len())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// What a service offers.
    Catalog(Service),
    /// Has the server load this model of its own before it is needed.
    Prepare(String),
    /// Formulas in words, in this language.
    Math {
        formulas: Vec<Formula>,
        language: String,
    },
    /// Has a service make the sound of a text. It answers once the first of it is there.
    Start(Service, Request),
    /// The words timed after the first `after`. The server waits for some to come.
    Timings {
        sound: Token,
        after: usize,
    },
    /// Its answer comes once the whole model has.
    Download(String),
    CancelDownload(String),
    Remove(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Catalog(Catalog),
    /// The words of each formula, or none for one that could not be read.
    Words(Vec<Option<String>>),
    Sound(Token),
    Timings(Report),
    Done,
}

impl Call {
    fn path(&self) -> String {
        match self {
            Self::Catalog(service) => format!("synthesis/{}/models", service.id()),
            Self::Start(service, _) => format!("synthesis/{}/stream", service.id()),
            Self::Prepare(_) => "synthesis/local/prepare".into(),
            Self::Math { .. } => "synthesis/math".into(),
            Self::Timings { .. } => "synthesis/timings".into(),
            Self::Download(_) => "synthesis/local/models/download".into(),
            Self::CancelDownload(_) => "synthesis/local/models/cancel".into(),
            Self::Remove(_) => "synthesis/local/models/remove".into(),
        }
    }

    /// What a POST sends; none for a GET.
    pub(super) fn body(&self) -> Option<Value> {
        Some(match self {
            Self::Catalog(_) => return None,
            Self::Prepare(model) => json!({"model": model}),
            Self::Math { formulas, language } => {
                let formulas = formulas.iter().take(MOST_FORMULAS);
                let formulas =
                    formulas.map(|(tex, display)| json!({"tex": tex, "display": display}));
                json!({"formulas": formulas.collect::<Vec<_>>(), "language": language})
            }
            Self::Start(_, request) => {
                let mut body = json!({"text": request.text, "model": request.model,
                    "voice": request.voice, "speed": request.speed, "language": request.language});
                if request.from > 0 {
                    body["from"] = request.from.into();
                }
                body
            }
            Self::Timings { sound, after } => json!({"token": *sound.0, "after": after}),
            Self::Download(id) | Self::CancelDownload(id) | Self::Remove(id) => {
                json!({"modelId": id})
            }
        })
    }

    /// How long its answer may take: what T3 waits for each.
    fn patience(&self) -> Patience {
        let seconds = match self {
            Self::Download(_) | Self::Prepare(_) => 30 * 60,
            Self::Start(..) => 130,
            _ => 30,
        };
        Patience {
            time: Duration::from_secs(seconds),
            bytes: LARGEST_ANSWER,
        }
    }

    pub(super) fn read(&self, answer: &[u8]) -> Option<Answer> {
        if let Self::Prepare(_) = self {
            return Some(Answer::Done);
        }
        let answer: Value = serde_json::from_slice(answer).ok()?;
        Some(match self {
            Self::Catalog(_) | Self::Download(_) | Self::CancelDownload(_) | Self::Remove(_) => {
                Answer::Catalog(Catalog::read(&answer)?)
            }
            Self::Math { .. } => {
                let words = answer["words"].as_array()?.iter();
                let words = words.map(|words| words.as_str().map(str::to_owned));
                Answer::Words(words.collect())
            }
            Self::Start(..) => {
                let token = answer["token"].as_str().filter(|token| !token.is_empty())?;
                Answer::Sound(Token(Zeroizing::new(token.to_owned())))
            }
            Self::Timings { .. } => Answer::Timings(Report::read(&answer)?),
            Self::Prepare(_) => Answer::Done,
        })
    }
}

/// Makes `call` on `server` with the client's `token`, until `cancel` gives it up.
pub fn send(server: &str, token: &str, call: &Call, cancel: &Cancel) -> Result<Answer, Failure> {
    let url = address(server, &call.path())?;
    let body = call.body().map(|body| {
        let body = Zeroizing::new(body.to_string().into_bytes());
        (JSON, body)
    });
    let refused = |status, answer: &[u8]| refused(call, status, answer);
    let answer = ask(&url, token, body, call.patience(), cancel, refused)?;
    call.read(&answer).ok_or_else(unreadable)
}

/// Gives `take` the sound as it comes, in MP3, until it returns false or `cancel` gives it up. A
/// sound cut before its end is a failure, where what came is kept.
pub fn listen(
    server: &str,
    sound: &Token,
    cancel: &Cancel,
    take: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<(), Cut> {
    let mut url = address(server, "synthesis/audio").map_err(|_| Cut::Unreachable)?;
    url.query_pairs_mut().append_pair("token", &sound.0);
    stream(&url, QUIET, cancel, take)
}

/// Why the server did not: `SpeechSynthesisError`'s messages, and those that dictation has too.
pub(super) fn refused(call: &Call, status: u16, answer: &[u8]) -> Failure {
    let error: Value = serde_json::from_slice(answer).unwrap_or_default();
    let reason = error["reason"].as_str().unwrap_or_default();
    match error["_tag"].as_str() {
        Some("SpeechSynthesisError") => {
            let service = error["provider"].as_str().unwrap_or("The service");
            speech_refusal(Service::read(service).label(), reason)
        }
        Some("EnvironmentRequestInvalidError") if reason == "speech_busy" => Failure::new(
            Reason::Busy,
            "Only one model can be downloaded or changed at a time. Wait for the current one to \
             finish, then try again.",
        ),
        Some("EnvironmentRequestInvalidError") if reason == "speech_unavailable" => Failure::new(
            Reason::Unavailable,
            "Read aloud is not available on this server.",
        ),
        None if status == 404 => {
            Failure::new(Reason::Missing, "This server is too old to read aloud.")
        }
        None if status == 413 => Failure::new(Reason::Failed, "This answer is too long to read."),
        _ => match call {
            Call::Download(_) if error["_tag"] == "EnvironmentInternalError" => Failure::new(
                Reason::Failed,
                "Could not download the model. Check the environment’s connection and disk space.",
            ),
            _ => refusal(status, answer),
        },
    }
}

fn speech_refusal(name: &str, reason: &str) -> Failure {
    let (kind, message) = match reason {
        "missing-key" => (
            Reason::Settings,
            format!("Add your {name} API key in Settings → Voice."),
        ),
        "unreadable-key" => (
            Reason::Settings,
            format!(
                "Unlock the API key vault on the selected environment. No text was sent to {name}."
            ),
        ),
        "key-changed" => (
            Reason::Failed,
            format!("The {name} API key changed. Start reading again."),
        ),
        "rejected-key" => (
            Reason::Settings,
            format!("{name} rejected the API key. Check its permissions and billing."),
        ),
        "rate-limit" => (
            Reason::Failed,
            format!("{name} reached a usage limit. Try again later."),
        ),
        "model-unavailable" => (
            Reason::Settings,
            format!("Choose an available {name} speech model in Settings → Voice."),
        ),
        "missing-model" => (
            Reason::Settings,
            "Download a local speech model in Settings → Voice.".to_owned(),
        ),
        "unavailable" | "" => (
            Reason::Failed,
            format!("{name} could not generate speech. Try again later."),
        ),
        other => (
            Reason::Failed,
            format!("{name} could not generate speech ({other})."),
        ),
    };
    Failure::new(kind, message)
}
