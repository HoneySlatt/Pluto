//! Which language a model writes, and which model to propose for the language wished.
//!
//! T3 proposes the best model for the browser's own language, which for an English system is one
//! that knows nothing else. Here *Automatic* means what it says: a person changes language from
//! one message to the next, so only a model that recognises it by itself, among several, will do.
//! One that knows English alone is proposed when English was chosen, and one that tells only a few
//! languages apart never is: it writes what is said in any other as one of them.

use super::{Engine, Model, ModelState};

/// The wish that names no language: the model recognises it, message by message.
pub const AUTOMATIC: &str = "auto";

/// The languages every cloud service takes a hint for; each detects many more
/// (`cloudSpeechLanguages`).
pub const CLOUD_LANGUAGES: [&str; 34] = [
    "ar", "bg", "ca", "cs", "da", "de", "el", "en", "es", "fa", "fi", "fr", "hi", "hr", "hu", "id",
    "it", "ja", "ko", "mk", "ms", "nl", "pl", "pt", "ro", "ru", "sk", "sv", "th", "tr", "uk", "ur",
    "vi", "zh",
];

/// The models proposed first, in this order: the lighter one, then the one that knows more
/// languages. Both detect the language.
const MULTILINGUAL: [&str; 2] = [
    "handy-computer/parakeet-tdt-0.6b-v3-gguf",
    "handy-computer/whisper-large-v3-turbo-gguf",
];

/// Up to so many languages, a model that recognises them is made for one part of the world:
/// SenseVoice knows five, Breeze two. The next one in T3's catalogue knows eight.
const FEW: usize = 5;

const ENGLISH: &str = "en";
/// T3's own default, which knows English alone.
const ENGLISH_ONLY: &str = "handy-computer/parakeet-unified-en-0.6b-gguf";

/// The language the server will really have this model write (`effectiveSpeechLanguage`):
/// [`AUTOMATIC`] when the model recognises it. The server applies the same rule, so a model that
/// knows several languages and cannot tell them apart writes English under Automatic.
pub fn effective<'a>(languages: &'a [impl AsRef<str>], detects: bool, wish: &'a str) -> &'a str {
    let known = |code: &str| languages.iter().map(AsRef::as_ref).find(|l| *l == code);
    match languages {
        [only] => only.as_ref(),
        _ if wish != AUTOMATIC && known(wish).is_some() => wish,
        _ if detects => AUTOMATIC,
        _ => known(ENGLISH)
            .or_else(|| languages.first().map(AsRef::as_ref))
            .unwrap_or(AUTOMATIC),
    }
}

/// What to do for the language wished.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Proposal<'a> {
    /// The selected model is installed and understands it.
    Ready,
    /// This one does, and is installed already: nothing to download.
    Use(&'a Model),
    /// This one would, once downloaded.
    Download(&'a Model),
    /// No model of this server does.
    Nothing,
}

/// The model to use for `wish`, `system` being the languages of the person's system. A model that
/// is installed goes before any download, and the selected one before the others. One that tells
/// few languages apart is only ever what the person selected.
pub fn propose<'a>(models: &'a [Model], wish: &str, system: &[String]) -> Proposal<'a> {
    let fits = |model: &&Model| {
        let (languages, detects) = (&model.languages, model.detects);
        if few(languages, detects) {
            let selected = model.active && model.installed();
            return selected && will_do(languages, detects, wish, system);
        }
        understands(languages, detects, wish)
    };
    let mut fitting: Vec<&Model> = models.iter().filter(fits).collect();
    if wish == AUTOMATIC {
        // A model is of no use when the person's language is not one of those it recognises.
        let knows = |model: &Model, code: &String| model.languages.contains(code);
        let spoken = system
            .iter()
            .filter(|code| fitting.iter().any(|model| knows(model, code)));
        let spoken: Vec<&String> = spoken.collect();
        let all = |model: &&Model| spoken.iter().all(|code| knows(model, code));
        if fitting.iter().any(all) {
            fitting.retain(all);
        }
    }
    let selected = fitting.iter().copied().find(|model| model.active);
    if selected.is_some_and(Model::installed) {
        return Proposal::Ready;
    }
    let preferred: &[&str] = if wish == ENGLISH {
        &[ENGLISH_ONLY, MULTILINGUAL[0], MULTILINGUAL[1]]
    } else {
        &MULTILINGUAL
    };
    let place = |model: &Model| {
        let place = preferred.iter().position(|id| *id == model.id);
        (place.unwrap_or(preferred.len()), !model.recommended)
    };
    let best = |models: &mut dyn Iterator<Item = &&'a Model>| -> Option<&'a Model> {
        models.copied().min_by_key(|model| place(model))
    };
    if let Some(installed) = best(&mut fitting.iter().filter(|model| model.installed())) {
        return Proposal::Use(installed);
    }
    let offered = |model: &&&Model| !matches!(model.state, ModelState::Unknown(_));
    selected
        .filter(|model| offered(&model))
        .or_else(|| best(&mut fitting.iter().filter(offered)))
        .map_or(Proposal::Nothing, Proposal::Download)
}

/// Whether what is said under `wish` comes out in the language it was said in.
fn understands(languages: &[String], detects: bool, wish: &str) -> bool {
    // One language alone is never "detected", whatever the model says of itself.
    effective(languages, detects, wish) == wish && (wish != AUTOMATIC || languages.len() > 1)
}

/// Whether the selected model will do for `wish`, when that is plain without the others:
/// [`propose`] says it otherwise.
fn will_do(languages: &[String], detects: bool, wish: &str, system: &[String]) -> bool {
    if !understands(languages, detects, wish) {
        return false;
    }
    // A system in English says nothing of what else its owner speaks, which a model of few
    // languages would write wrongly.
    let known = !few(languages, detects) || system.iter().any(|code| code != ENGLISH);
    wish != AUTOMATIC || known && system.iter().all(|code| languages.contains(code))
}

impl Engine {
    /// Whether it will do for `wish`, when that is plain without the other models.
    pub fn fits(&self, wish: &str, system: &[String]) -> bool {
        will_do(&self.languages, self.detects, wish, system)
    }
}

/// Whether a model recognises the language among few: what is said in any other comes out as one
/// of them.
fn few(languages: &[String], detects: bool) -> bool {
    detects && (2..=FEW).contains(&languages.len())
}

/// The languages of a model that recognises them among few, to be said wherever it would serve
/// under Automatic: `Chinese, English and Japanese`.
pub fn few_languages(languages: &[String], detects: bool) -> Option<String> {
    if !few(languages, detects) {
        return None;
    }
    let names: Vec<&str> = languages.iter().map(|code| language_name(code)).collect();
    let (last, others) = names.split_last()?;
    Some(format!("{} and {last}", others.join(", ")))
}

/// The languages of the person's system, the preferred one first, as models name them.
pub fn system_languages() -> Vec<String> {
    let variables = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"];
    let values = variables.map(|name| std::env::var(name).unwrap_or_default());
    codes(&values)
}

/// The language codes in the values of the locale variables (`fr_FR.UTF-8`, `fr:en`), each once.
pub(super) fn codes(values: &[String]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for locale in values.iter().flat_map(|value| value.split(':')) {
        let code = locale.split(['_', '-', '.', '@']).next();
        let code = code.unwrap_or_default().to_lowercase();
        // Neither `C` nor `POSIX` is a language.
        if (2..=3).contains(&code.len()) && !found.contains(&code) {
            found.push(code);
        }
    }
    found
}

/// A language in English, or its code when it has no name here.
pub fn language_name(code: &str) -> &str {
    let found = NAMES.binary_search_by_key(&code, |(known, _)| known);
    found.map_or(code, |index| NAMES[index].1)
}

/// The languages of T3's catalogue, named as `Intl.DisplayNames` names them, by code.
#[rustfmt::skip]
const NAMES: [(&str, &str); 104] = [
    ("af", "Afrikaans"), ("am", "Amharic"), ("ar", "Arabic"), ("as", "Assamese"),
    ("az", "Azerbaijani"), ("ba", "Bashkir"), ("be", "Belarusian"), ("bg", "Bulgarian"),
    ("bn", "Bangla"), ("bo", "Tibetan"), ("br", "Breton"), ("bs", "Bosnian"), ("ca", "Catalan"),
    ("cs", "Czech"), ("cy", "Welsh"), ("da", "Danish"), ("de", "German"), ("el", "Greek"),
    ("en", "English"), ("es", "Spanish"), ("et", "Estonian"), ("eu", "Basque"), ("fa", "Persian"),
    ("fi", "Finnish"), ("fil", "Filipino"), ("fo", "Faroese"), ("fr", "French"), ("ga", "Irish"),
    ("gl", "Galician"), ("gu", "Gujarati"), ("ha", "Hausa"), ("haw", "Hawaiian"),
    ("he", "Hebrew"), ("hi", "Hindi"), ("hr", "Croatian"), ("ht", "Haitian Creole"),
    ("hu", "Hungarian"), ("hy", "Armenian"), ("id", "Indonesian"), ("is", "Icelandic"),
    ("it", "Italian"), ("ja", "Japanese"), ("jw", "Javanese"), ("ka", "Georgian"),
    ("kk", "Kazakh"), ("km", "Khmer"), ("kn", "Kannada"), ("ko", "Korean"), ("ky", "Kyrgyz"),
    ("la", "Latin"), ("lb", "Luxembourgish"), ("ln", "Lingala"), ("lo", "Lao"),
    ("lt", "Lithuanian"), ("lv", "Latvian"), ("mg", "Malagasy"), ("mi", "Māori"),
    ("mk", "Macedonian"), ("ml", "Malayalam"), ("mn", "Mongolian"), ("mr", "Marathi"),
    ("ms", "Malay"), ("mt", "Maltese"), ("my", "Burmese"), ("nb", "Norwegian Bokmål"),
    ("ne", "Nepali"), ("nl", "Dutch"), ("nn", "Norwegian Nynorsk"), ("no", "Norwegian"),
    ("oc", "Occitan"), ("pa", "Punjabi"), ("pl", "Polish"), ("ps", "Pashto"),
    ("pt", "Portuguese"), ("ro", "Romanian"), ("ru", "Russian"), ("sa", "Sanskrit"),
    ("sd", "Sindhi"), ("si", "Sinhala"), ("sk", "Slovak"), ("sl", "Slovenian"), ("sn", "Shona"),
    ("so", "Somali"), ("sq", "Albanian"), ("sr", "Serbian"), ("su", "Sundanese"),
    ("sv", "Swedish"), ("sw", "Swahili"), ("ta", "Tamil"), ("te", "Telugu"), ("tg", "Tajik"),
    ("th", "Thai"), ("tk", "Turkmen"), ("tl", "Filipino"), ("tr", "Turkish"), ("tt", "Tatar"),
    ("uk", "Ukrainian"), ("ur", "Urdu"), ("uz", "Uzbek"), ("vi", "Vietnamese"), ("yi", "Yiddish"),
    ("yo", "Yoruba"), ("yue", "Cantonese"), ("zh", "Chinese"),
];
