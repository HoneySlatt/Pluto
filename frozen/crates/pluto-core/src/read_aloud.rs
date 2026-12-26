//! Reading an answer aloud, as T3 has it (`contracts/readAloud.ts`, `shared/readAloud.ts`): the
//! server, or a service it speaks to, turns the text into sound, and the client plays it and shows
//! the word being said. Here are the setting, what the server says of its voices, the requests, the
//! text said for an answer, and which word is said at which second. Playing belongs to the client.
//!
//! What a newer client or server says that is not known here is kept as an `Unknown`, for the
//! client to show.

mod calls;
mod mp3;
mod speech;
#[cfg(test)]
mod tests;
mod timings;
mod words;

use serde_json::{Value, json};

use crate::voice::{self, AUTOMATIC, ModelState, PROVIDERS, Provider};

pub use calls::{Answer, Call, Request, Token, listen, send};
pub use mp3::{Frame, start_at};
pub use speech::{Block, Chunk, Formula, Part, Piece, Shown, Speech, formulas};
pub use timings::{Report, Timed, Timings};
pub use words::is_bare_address;

/// The most one request may hold, in UTF-16 units: a longer answer is read in several.
pub const LONGEST_TEXT: usize = 32_000;
/// The speeds offered (`READ_ALOUD_SPEEDS`).
pub const SPEEDS: [f64; 4] = [0.75, 1.0, 1.25, 1.5];
/// Those the server takes.
const SPEED_LIMITS: (f64, f64) = (0.7, 1.5);
/// The model that times the words, among those the server downloads.
pub const WORD_TIMING: &str = "word-timing";
/// The key of the client's setting.
pub const SETTING: &str = "readAloud";

/// Whether this server reads aloud. It has no capability of its own for it: this one came a few
/// days after, in the same release.
pub fn offered(config: &Value) -> bool {
    voice::Capabilities::read(config).pcm16
}

/// The companies the server sends an answer's text to.
pub fn cloud() -> impl Iterator<Item = &'static Provider> {
    // OpenAI's voices are not among them.
    PROVIDERS.iter().filter(|provider| provider.id != "openai")
}

/// What reads the answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Service {
    Off,
    /// The voices of the system a client runs on: this one does not use them.
    System,
    /// A model of the server's own.
    Local,
    Cloud(&'static Provider),
    /// Written by a client that knows more.
    Unknown(String),
}

impl Service {
    fn read(id: &str) -> Self {
        match id {
            // Services that T3 withdrew.
            "off" | "openai" | "chatgpt" => Self::Off,
            "system" => Self::System,
            "local" => Self::Local,
            other => cloud()
                .find(|provider| provider.id == other)
                .map_or_else(|| Self::Unknown(other.to_owned()), Self::Cloud),
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Self::Off => "off",
            Self::System => "system",
            Self::Local => "local",
            Self::Cloud(provider) => provider.id,
            Self::Unknown(id) => id,
        }
    }

    /// Its name (`READ_ALOUD_LABELS`).
    pub fn label(&self) -> &str {
        match self {
            Self::Off => "Off",
            Self::System => "System voices",
            Self::Local => "Local model",
            Self::Cloud(provider) if provider.id == "xai" => "Grok TTS",
            Self::Cloud(provider) => provider.label,
            Self::Unknown(id) => id,
        }
    }

    /// Whether the server has something to do with it.
    pub fn on_the_server(&self) -> bool {
        matches!(self, Self::Local | Self::Cloud(_))
    }
}

/// The client's setting, `readAloud`. What is missing or cannot be read has T3's own value.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub service: Service,
    /// The server it was chosen for.
    pub environment: Option<String>,
    /// Empty for the service's own choice, as the voice.
    pub model: String,
    pub voice: String,
    pub speed: f64,
    /// A code, or [`AUTOMATIC`].
    pub language: String,
    pub skip_code: bool,
}

/// The settings of someone who never chose any.
fn unset() -> Value {
    json!({"provider": "off", "environmentId": null, "model": "", "voice": "", "speed": 1,
        "language": AUTOMATIC, "skipCodeBlocks": true, "backgroundPlayback": true})
}

impl Settings {
    pub fn read(setting: &Value) -> Self {
        let text = |key: &str| setting[key].as_str().unwrap_or_default().trim().to_owned();
        let speed = setting["speed"].as_f64().unwrap_or(1.0);
        let language = text("language");
        Self {
            service: Service::read(setting["provider"].as_str().unwrap_or("off")),
            environment: setting["environmentId"].as_str().map(str::to_owned),
            model: text("model"),
            voice: text("voice"),
            speed: speed.clamp(SPEED_LIMITS.0, SPEED_LIMITS.1),
            language: if language.is_empty() {
                AUTOMATIC.to_owned()
            } else {
                language
            },
            skip_code: setting["skipCodeBlocks"].as_bool().unwrap_or(true),
        }
    }

    /// The server chosen to read, by its id. None reads before one is chosen.
    pub fn server(&self) -> Option<&str> {
        self.environment.as_deref().filter(|id| !id.is_empty())
    }

    /// Whether `environment` was chosen to read.
    pub fn reads_on(&self, environment: &str) -> bool {
        self.server() == Some(environment)
    }

    /// `setting` with `changes`, and all that this client does not know in it.
    pub fn changed(setting: &Value, changes: &Value) -> Value {
        let mut whole = unset();
        let fields = [setting, changes].into_iter().filter_map(Value::as_object);
        for (key, value) in fields.flatten() {
            whole[key] = value.clone();
        }
        whole
    }

    /// The changes that choose `service` on the server `environment`: the model and the voice were
    /// the last one's.
    pub fn choosing(service: &Service, environment: &str) -> Value {
        let environment = service.on_the_server().then_some(environment);
        json!({"provider": service.id(), "environmentId": environment, "model": "", "voice": ""})
    }
}

/// What a service of the server offers (`SpeechSynthesisCatalog`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catalog {
    pub default_model: String,
    /// The person chooses among its models.
    pub models_offered: bool,
    pub voices_offered: bool,
    pub models: Vec<Model>,
    /// The model that times the words, when the service does not.
    pub word_timing: Option<Install>,
    /// Why it cannot read now, in the server's words.
    pub error: Option<String>,
    speeds_up: bool,
}

/// One of its models.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Their ids and their names.
    pub voices: Vec<(String, String)>,
    /// The codes of those it speaks; none when it does not say.
    pub languages: Vec<String>,
    pub recommended: bool,
    /// For a model the server downloads.
    pub install: Option<Install>,
    speeds_up: Option<bool>,
}

/// Where a download is.
#[derive(Clone, Debug, PartialEq)]
pub struct Install {
    pub state: ModelState,
    /// In bytes.
    pub size: u64,
    pub downloaded: u64,
    /// The file it is used from, outside the server's own folder: a removal only forgets it.
    pub linked_from: Option<String>,
}

impl Install {
    fn read(install: &Value) -> Option<Self> {
        Some(Self {
            state: ModelState::read(install["state"].as_str()?),
            size: voice::bytes(&install["size"]),
            downloaded: voice::bytes(&install["downloaded"]),
            linked_from: install["linkedFrom"].as_str().map(str::to_owned),
        })
    }

    pub fn arriving(&self) -> bool {
        self.state.arriving()
    }

    pub fn installed(&self) -> bool {
        self.state == ModelState::Installed
    }

    /// How much of it has come, in percent, never all of it.
    pub fn percent(&self) -> u64 {
        voice::percent(self.downloaded, self.size)
    }

    pub fn size_label(&self) -> String {
        voice::size_label(self.size)
    }
}

impl Model {
    fn read(model: &Value) -> Option<Self> {
        let id = model["id"].as_str().filter(|id| !id.is_empty())?;
        let text = |key: &str| model[key].as_str().unwrap_or_default().to_owned();
        let voices = voice::strings(&model["voices"]).into_iter();
        let voices = voices.map(|voice| {
            let name = model["voiceNames"][&voice].as_str().unwrap_or(&voice);
            (voice.clone(), name.to_owned())
        });
        Some(Self {
            id: id.to_owned(),
            name: model["name"].as_str().unwrap_or(id).to_owned(),
            description: text("description"),
            voices: voices.collect(),
            languages: voice::strings(&model["languages"]),
            recommended: model["recommended"] == true,
            install: Install::read(&model["install"]),
            speeds_up: model["speedAppliedByProvider"].as_bool(),
        })
    }
}

impl Catalog {
    fn read(answer: &Value) -> Option<Self> {
        let models = answer["models"].as_array()?.iter();
        let error = answer["error"].as_str().map(str::trim);
        Some(Self {
            default_model: answer["defaultModel"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            models_offered: answer["supportsModelSelection"] == true,
            voices_offered: answer["supportsVoiceSelection"] == true,
            models: models.filter_map(Model::read).collect(),
            word_timing: Install::read(&answer["wordTimingModel"]),
            error: error.filter(|error| !error.is_empty()).map(str::to_owned),
            speeds_up: answer["speedAppliedByProvider"] == true,
        })
    }

    /// The model that reads: the one chosen, or the service's own.
    pub fn model<'a>(&'a self, chosen: &'a str) -> &'a str {
        if chosen.is_empty() {
            &self.default_model
        } else {
            chosen
        }
    }

    pub fn find(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|model| model.id == id)
    }

    /// Whether the sound of the model `id` comes at the speed asked for. Else the player speeds it
    /// up.
    pub fn speeds_up(&self, id: &str) -> bool {
        let own = self.find(id).and_then(|model| model.speeds_up);
        own.unwrap_or(self.speeds_up)
    }

    /// Something it can download is on its way.
    pub fn arriving(&self) -> bool {
        let models = self
            .models
            .iter()
            .filter_map(|model| model.install.as_ref());
        models.chain(&self.word_timing).any(Install::arriving)
    }
}
