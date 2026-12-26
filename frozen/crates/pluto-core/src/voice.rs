//! Dictation, as T3 has it (`contracts/speech.ts`, `shared/speech.ts`): the client records, and the
//! server, or a cloud service the server speaks to, turns the sound into text. Here are what the
//! server says of its models, which of them fits a language, the requests, and where a transcript
//! goes in a draft. Recording belongs to the client.
//!
//! What a newer server says that is not known here is kept as an `Unknown`, for the client to show.

pub(crate) mod calls;
mod insertion;
mod language;
#[cfg(test)]
mod tests;
mod vocabulary;

use serde_json::{Value, json};

pub use calls::{Answer, Call, Cleaning, Draft, Failure, Key, Reason, Recorded, Sound, send};
pub use insertion::{Commit, Place, commit};
pub use language::{
    AUTOMATIC, CLOUD_LANGUAGES, Proposal, effective, few_languages, language_name, propose,
    system_languages,
};
pub use vocabulary::{Vocabulary, Word, add_words, read_words, words_to_setting};

/// Samples a second of what is recorded, on one channel, as signed 16-bit little-endian numbers.
pub const SAMPLE_RATE: usize = 16_000;
/// The longest recording, five minutes, in bytes.
pub const LONGEST: usize = 5 * 60 * SAMPLE_RATE * 2;

/// What this server can do with a recording, from the capabilities it announces. One older than
/// dictation announces none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Capabilities {
    /// It transcribes with a model of its own.
    pub server: bool,
    /// It sends the recording to a cloud service.
    pub cloud: bool,
    /// It reads 16-bit samples, half the size of the others.
    pub pcm16: bool,
}

impl Capabilities {
    pub fn read(config: &Value) -> Self {
        let has = |name: &str| config["environment"]["capabilities"][name] == true;
        Self {
            server: has("voiceTranscription"),
            cloud: has("cloudVoiceTranscription"),
            pcm16: has("voicePcm16"),
        }
    }

    pub fn any(self) -> bool {
        self.server || self.cloud
    }
}

/// The model the server would transcribe with now (`EnvironmentSpeechStatus`).
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// This machine cannot run a model, and why.
    Unsupported(String),
    Supported(Engine),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub model_id: String,
    pub model: String,
    pub state: EngineState,
    pub languages: Vec<String>,
    pub detects: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EngineState {
    MissingModel,
    Ready,
    Transcribing,
    Unknown(String),
}

impl Status {
    pub(crate) fn read(answer: &Value) -> Option<Self> {
        if !answer["supported"].as_bool()? {
            let reason = answer["reason"].as_str().unwrap_or_default().trim();
            return Some(Self::Unsupported(reason.to_owned()));
        }
        let model_id = answer["modelId"].as_str()?.to_owned();
        let state = match answer["state"].as_str()? {
            "missing-model" => EngineState::MissingModel,
            "ready" => EngineState::Ready,
            "transcribing" => EngineState::Transcribing,
            other => EngineState::Unknown(other.to_owned()),
        };
        let model = answer["model"].as_str().unwrap_or(&model_id).to_owned();
        Some(Self::Supported(Engine {
            model,
            model_id,
            state,
            languages: strings(&answer["languages"]),
            detects: answer["supportsLanguageDetection"] == true,
        }))
    }
}

/// One of the models the server can download (`EnvironmentSpeechModel`).
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    /// In bytes.
    pub size: u64,
    /// The codes of the languages it was made for.
    pub languages: Vec<String>,
    /// It recognises by itself which of them is spoken.
    pub detects: bool,
    pub translates: bool,
    pub recommended: bool,
    /// The one the server transcribes with.
    pub active: bool,
    pub state: ModelState,
    pub downloaded: u64,
    /// The file it is used from, when it lives outside the server's own folder: a removal only
    /// forgets it.
    pub linked_from: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelState {
    Downloadable,
    Downloading,
    Verifying,
    Installed,
    Unknown(String),
}

impl ModelState {
    pub(crate) fn read(state: &str) -> Self {
        match state {
            "downloadable" => Self::Downloadable,
            "downloading" => Self::Downloading,
            "verifying" => Self::Verifying,
            "installed" => Self::Installed,
            other => Self::Unknown(other.to_owned()),
        }
    }

    /// Its bytes are on their way, or being checked.
    pub fn arriving(&self) -> bool {
        matches!(self, Self::Downloading | Self::Verifying)
    }
}

impl Model {
    fn read(model: &Value) -> Option<Self> {
        let id = model["id"].as_str().filter(|id| !id.is_empty())?;
        let state = ModelState::read(model["state"].as_str()?);
        Some(Self {
            id: id.to_owned(),
            name: model["name"].as_str().unwrap_or(id).to_owned(),
            description: model["description"].as_str().unwrap_or_default().to_owned(),
            size: bytes(&model["size"]),
            languages: strings(&model["languages"]),
            detects: model["supportsLanguageDetection"] == true,
            translates: model["supportsTranslation"] == true,
            recommended: model["recommended"] == true,
            active: model["active"] == true,
            state,
            downloaded: bytes(&model["downloaded"]),
            linked_from: model["linkedFrom"].as_str().map(str::to_owned),
        })
    }

    pub fn installed(&self) -> bool {
        self.state == ModelState::Installed
    }

    pub fn arriving(&self) -> bool {
        self.state.arriving()
    }

    /// How much of it has come, in percent (`speechModelDownloadPercent`). Never 100: the last
    /// bytes come before the server has finished with the file.
    pub fn percent(&self) -> u64 {
        percent(self.downloaded, self.size)
    }

    /// Its size as T3 writes it: `697 MB`, `2.2 GB`.
    pub fn size_label(&self) -> String {
        size_label(self.size)
    }
}

pub(crate) fn percent(downloaded: u64, size: u64) -> u64 {
    let percent = downloaded.saturating_mul(100) / size.max(1);
    percent.min(99)
}

pub(crate) fn size_label(size: u64) -> String {
    let megabytes = size as f64 / (1024.0 * 1024.0);
    if megabytes < 1024.0 {
        format!("{} MB", megabytes.round())
    } else {
        format!("{:.1} GB", megabytes / 1024.0)
    }
}

/// The models in the server's order; what cannot be read as one is left out.
pub(crate) fn read_models(answer: &Value) -> Option<Vec<Model>> {
    let models = answer["models"].as_array()?;
    Some(models.iter().filter_map(Model::read).collect())
}

/// A company the server sends recordings to, once it holds a key of its own for it.
#[derive(Debug, PartialEq)]
pub struct Provider {
    pub id: &'static str,
    /// The company, which is told in every message about what leaves the machine.
    pub company: &'static str,
    /// The service (`CLOUD_SPEECH_LABELS`).
    pub label: &'static str,
}

pub static PROVIDERS: [Provider; 4] = [
    Provider {
        id: "openai",
        company: "OpenAI",
        label: "OpenAI",
    },
    Provider {
        id: "xai",
        company: "xAI",
        label: "Grok Voice Transcribe",
    },
    Provider {
        id: OPENROUTER,
        company: "OpenRouter",
        label: "OpenRouter",
    },
    Provider {
        id: "elevenlabs",
        company: "ElevenLabs",
        label: "ElevenLabs",
    },
];

/// The one service that asks which model to use.
pub const OPENROUTER: &str = "openrouter";
pub const OPENROUTER_MODEL: &str = "openai/whisper-large-v3-turbo";

impl Provider {
    pub fn find(id: &str) -> Option<&'static Self> {
        PROVIDERS.iter().find(|provider| provider.id == id)
    }

    /// What leaves the machine and to whom (`speechCopy.ts`), `server` being the server's name.
    pub fn disclosure(&self, server: &str) -> String {
        if self.id == OPENROUTER {
            return format!(
                "After you stop, {server} sends the recording to OpenRouter. OpenRouter chooses who runs your model. The server requests zero data retention; your OpenRouter account may allow safety retention."
            );
        }
        format!(
            "After you stop, {server} sends your recording and vocabulary hints, including project names, to {}.",
            self.company
        )
    }
}

/// Which services the server holds a key for: whether there is one, never the key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys(Vec<(String, bool)>);

impl Keys {
    pub(crate) fn read(answer: &Value) -> Option<Self> {
        let keys = answer.as_object()?.iter();
        let keys = keys.filter_map(|(id, held)| Some((id.clone(), held.as_bool()?)));
        Some(Self(keys.collect()))
    }

    /// Whether the server holds a key for `provider`; none when it does not know the service.
    pub fn held(&self, provider: &str) -> Option<bool> {
        let mut keys = self.0.iter();
        keys.find(|(id, _)| id == provider).map(|(_, held)| *held)
    }

    /// The keys once `provider`'s was saved, or removed.
    pub fn set(&mut self, provider: &str, held: bool) {
        match self.0.iter_mut().find(|(id, _)| id == provider) {
            Some(key) => key.1 = held,
            None => self.0.push((provider.to_owned(), held)),
        }
    }
}

/// Where the text is made: the client's own setting.
#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    /// Nothing was chosen yet.
    Unset,
    Off,
    /// What was chosen was chosen for another server, by its own model or by a cloud service: this
    /// one is not chosen instead.
    Elsewhere,
    /// On the server itself, with a model it downloaded.
    Server,
    Cloud {
        provider: &'static Provider,
        /// OpenRouter's model.
        model: Option<String>,
    },
    /// Written by a client that knows more: a service, or a way.
    Unknown(String),
}

impl Destination {
    /// The setting as this server's client reads it.
    pub fn read(setting: &Value, environment: &str) -> Self {
        if setting == "off" {
            return Self::Off;
        }
        let kind = match setting["kind"].as_str() {
            Some(kind @ ("environment" | "cloud")) => kind,
            Some(other) => return Self::Unknown(other.to_owned()),
            None if setting.is_null() => return Self::Unset,
            None => return Self::Unknown(setting.as_str().unwrap_or("unnamed").to_owned()),
        };
        if setting["environmentId"].as_str() != Some(environment) {
            return Self::Elsewhere;
        }
        if kind == "environment" {
            return Self::Server;
        }
        let service = setting["provider"].as_str().unwrap_or("unnamed");
        match Provider::find(service) {
            Some(provider) => Self::Cloud {
                provider,
                model: (provider.id == OPENROUTER).then(|| {
                    let model = setting["model"].as_str();
                    model.unwrap_or(OPENROUTER_MODEL).to_owned()
                }),
            },
            None => Self::Unknown(service.to_owned()),
        }
    }

    /// The setting that says it; none for one this client did not write and cannot change.
    pub fn setting(&self, environment: &str) -> Option<Value> {
        match self {
            Self::Off => Some("off".into()),
            Self::Server => Some(json!({"kind": "environment", "environmentId": environment})),
            Self::Cloud { provider, model } => {
                let mut setting = json!({
                    "kind": "cloud", "environmentId": environment, "provider": provider.id,
                });
                if let Some(model) = model {
                    setting["model"] = model.as_str().into();
                }
                Some(setting)
            }
            Self::Unset | Self::Elsewhere | Self::Unknown(_) => None,
        }
    }
}

pub(crate) fn strings(list: &Value) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(|item| Some(item.as_str()?.to_owned()))
        .collect()
}

/// A number of bytes, which JavaScript may write with a fraction.
pub(crate) fn bytes(size: &Value) -> u64 {
    size.as_f64().map_or(0, |size| size.max(0.0) as u64)
}
