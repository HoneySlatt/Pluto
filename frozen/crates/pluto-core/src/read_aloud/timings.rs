//! Which word is said at which second of a sound (`createTimedWords`).

use std::ops::Range;

use serde_json::Value;

use super::Speech;

/// A sound started at a word begins up to one frame before it: the word counts from there.
const TOLERANCE: f64 = 0.06;

/// A word of a sound, and when it is said.
#[derive(Clone, Debug, PartialEq)]
pub struct Timed {
    /// In the speech.
    pub text: Range<usize>,
    /// In seconds of the sound.
    pub from: f64,
}

/// What the server says of a sound's words, some at a time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Where each is in the text of the request, in UTF-16 units, and when it starts.
    words: Vec<(Range<usize>, f64)>,
    /// How many it listed, which is where the next question starts.
    pub(super) listed: usize,
    /// No more will come.
    pub done: bool,
    /// How long the sound is, once all of it was made.
    pub seconds: Option<f64>,
}

impl Report {
    pub(super) fn read(answer: &Value) -> Option<Self> {
        let words = answer["words"].as_array()?;
        let number = |value: &Value| value.as_f64().filter(|number| *number >= 0.0);
        let read = |word: &Value| {
            let start = word["start"].as_u64()? as usize;
            let end = word["end"].as_u64()? as usize;
            Some((start..end, number(&word["startSeconds"])?))
        };
        Some(Self {
            words: words.iter().filter_map(read).collect(),
            listed: words.len(),
            done: answer["done"].as_bool()?,
            seconds: number(&answer["durationSeconds"]),
        })
    }
}

/// The words of one sound in their order, as far as they are known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timings {
    words: Vec<Timed>,
    /// They were spread over the sound by their length: good enough to show, not to start from.
    estimated: bool,
    /// How many the server listed.
    listed: usize,
}

impl Timings {
    /// How many words the server listed so far, for the next question.
    pub fn listed(&self) -> usize {
        self.listed
    }

    /// Adds what the server said of the sound made for `span` of `speech`. A server that times
    /// nothing says how long the sound is, and the words are spread over it.
    pub fn add(&mut self, report: &Report, speech: &Speech, span: Range<usize>) {
        self.listed += report.listed;
        for (units, from) in &report.words {
            let start = speech.after_units(span.start, units.start);
            let end = speech.after_units(span.start, units.end).min(span.end);
            // One that goes back in time would be lost to the search.
            let last = self.words.last().map_or(0.0, |last| last.from);
            if start < end && *from >= last {
                let text = start..end;
                self.words.push(Timed { text, from: *from });
            }
        }
        if let Some(seconds) = report.seconds
            && report.done
            && self.listed == 0
        {
            self.words = estimate(speech, span, seconds);
            self.estimated = true;
        }
    }

    /// The word said at `seconds`, by its rank: the last one started.
    pub fn at(&self, seconds: f64) -> Option<usize> {
        let started = |word: &Timed| word.from <= seconds + TOLERANCE;
        self.words.partition_point(started).checked_sub(1)
    }

    pub fn word(&self, rank: usize) -> Option<&Timed> {
        self.words.get(rank)
    }

    /// When the word after the one of this rank starts to show, or the first one.
    pub fn next(&self, rank: Option<usize>) -> Option<f64> {
        let next = self.words.get(rank.map_or(0, |rank| rank + 1))?;
        Some(next.from - TOLERANCE)
    }

    /// When the word that holds `at` starts, if the server said so. The server's words are cut at
    /// the spaces alone, so one may span two sentences: its start is then the first one's.
    pub fn start_of(&self, at: usize, speech: &Speech) -> Option<f64> {
        if self.estimated {
            return None;
        }
        let holds = self.words.partition_point(|word| word.text.end <= at);
        let word = self.words.get(holds)?;
        (word.text.start >= speech.word_at(at).start).then_some(word.from)
    }
}

/// Spreads the words of `span` over the sound by their length, with a longer pause after a mark.
fn estimate(speech: &Speech, span: Range<usize>, seconds: f64) -> Vec<Timed> {
    let text = speech.chars(span.clone());
    let mut words: Vec<(Range<usize>, usize)> = Vec::new();
    let mut at = 0;
    for word in text.split(|c| c.is_whitespace()) {
        if let Some(last) = word.last() {
            let pause = match last {
                '.' | '!' | '?' | '。' | '！' | '？' => 4,
                ',' | ';' | ':' | '，' | '、' | '；' | '：' => 2,
                _ => 0,
            };
            let start = span.start + at;
            let range = start..start + word.len();
            words.push((range.clone(), speech.units(range) + 1 + pause));
        }
        at += word.len() + 1;
    }
    let total: usize = words.iter().map(|(_, weight)| weight).sum();
    let mut before = 0;
    let timed = words.into_iter().map(|(text, weight)| {
        let from = before as f64 / total as f64 * seconds;
        before += weight;
        Timed { text, from }
    });
    timed.collect()
}
