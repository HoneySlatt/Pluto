//! The dictionary: words spelled the person's way, whatever language the rest is said in. It is how
//! a technical word in English comes out right in the middle of a French sentence.

use serde_json::{Value, json};

/// The server refuses a longer dictionary, word or list of misspellings.
const MOST_WORDS: usize = 100;
const MOST_ALIASES: usize = 8;
const LONGEST_WORD: usize = 50;
const MOST_HINTS: usize = 8;

/// A word, and the spellings it replaces (`SpeechCustomWord`).
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub term: String,
    pub aliases: Vec<String>,
}

/// The words of a setting, the client's or the server's. What is no word is left out.
pub fn read_words(setting: &Value) -> Vec<Word> {
    let words = setting.as_array().into_iter().flatten();
    words
        .filter_map(|word| {
            Some(Word {
                term: word["term"].as_str()?.to_owned(),
                aliases: super::strings(&word["aliases"]),
            })
        })
        .collect()
}

pub fn words_to_setting(words: &[Word]) -> Value {
    let words = words.iter();
    words
        .map(|word| json!({"term": word.term, "aliases": word.aliases}))
        .collect()
}

/// Adds the words typed in one go, separated by commas or lines, and says why one was refused.
/// With `of`, they are misspellings of that word.
pub fn add_words(words: &mut Vec<Word>, of: Option<usize>, typed: &str) -> Result<(), String> {
    let mut added = words.clone();
    for typed in typed.split([',', '\n']) {
        let typed = tidy(typed);
        if typed.is_empty() {
            continue;
        }
        if length(&typed) > LONGEST_WORD {
            return Err(format!(
                "“{typed}” is longer than {LONGEST_WORD} characters."
            ));
        }
        let spellings = |word: &Word| -> bool {
            let mut all = std::iter::once(&word.term).chain(&word.aliases);
            all.any(|known| key(known) == key(&typed))
        };
        if added.iter().any(spellings) {
            return Err(format!("“{typed}” is already in your dictionary."));
        }
        let full = added.len() >= MOST_WORDS;
        match of.and_then(|index| added.get_mut(index)) {
            Some(word) if word.aliases.len() >= MOST_ALIASES => {
                return Err(format!("A word keeps {MOST_ALIASES} misspellings at most."));
            }
            Some(word) => word.aliases.push(typed),
            None if full => {
                return Err(format!("The dictionary holds {MOST_WORDS} words at most."));
            }
            None => added.push(Word {
                term: typed,
                aliases: Vec::new(),
            }),
        }
    }
    *words = added;
    Ok(())
}

/// What goes with a recording (`resolveSpeechVocabulary`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vocabulary {
    pub words: Vec<Word>,
    /// Words that only steer the recognition, such as the project's name.
    pub hints: Vec<String>,
}

impl Vocabulary {
    /// The project's spellings win over the person's own, and no spelling is said twice: the
    /// server refuses such a dictionary, and with it the recording.
    pub fn new(project: &[Word], own: &[Word], hints: &[&str]) -> Self {
        let mut seen = std::collections::HashSet::new();
        let mut words = Vec::new();
        for word in project.iter().chain(own) {
            let term = tidy(&word.term);
            if !(1..=LONGEST_WORD).contains(&length(&term)) || !seen.insert(key(&term)) {
                continue;
            }
            let aliases = word.aliases.iter().map(|alias| tidy(alias));
            let aliases = aliases.filter(|alias| {
                (1..=LONGEST_WORD).contains(&length(alias)) && seen.insert(key(alias))
            });
            let aliases = aliases.take(MOST_ALIASES).collect();
            words.push(Word { term, aliases });
        }
        words.truncate(MOST_WORDS);
        let hints = hints.iter().map(|hint| tidy(hint));
        let hints = hints
            .filter(|hint| (1..=LONGEST_WORD).contains(&length(hint)) && seen.insert(key(hint)));
        Self {
            hints: hints.take(MOST_HINTS).collect(),
            words,
        }
    }
}

/// Without the spaces around it, those inside made one.
fn tidy(word: &str) -> String {
    word.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Two spellings that differ only by case are one.
fn key(word: &str) -> String {
    word.to_lowercase()
}

/// As the server counts it.
fn length(word: &str) -> usize {
    word.encode_utf16().count()
}
