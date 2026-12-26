//! The text that is said for an answer, and where each of its characters is shown
//! (`readAloudSpeech`).
//!
//! The client gives the answer as it lays it out: blocks of pieces, one for each text it draws.
//! T3 starts from the Markdown, and its renderers then look for the words in what they show; here a
//! character said knows its place, so that nothing has to be looked for.

use std::ops::Range;

use super::words;

/// A sentence or more, said together: a paragraph, a heading, a row of a table, a block of code.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    /// The texts it is drawn as: the cells of a row, or one.
    pub pieces: Vec<Piece>,
    /// It is shown and not said: code that is skipped, a diagram.
    pub silent: bool,
}

/// A text the client lays out by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// How the client knows it.
    pub id: u64,
    pub parts: Vec<Part>,
}

/// What a piece is made of, in its order.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// Said as it is shown.
    Text(String),
    /// A chip or a label, said by its name.
    Named(String),
    /// A file, said by its name and its lines.
    File {
        name: String,
        line: Option<u32>,
        /// The last one of a range.
        end_line: Option<u32>,
    },
    /// The bare address of a web page.
    Address(String),
    /// A formula, by its LaTeX: said in the words the server finds for it.
    Formula {
        tex: String,
        display: bool,
    },
    Break,
    /// Shown, and not said: the mark of a note, a task's box.
    Silent,
}

/// Where a character said is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// The piece, by its rank in the answer.
    piece: u32,
    part: u32,
    /// The character of the part, or none for one that is shown as a whole.
    at: Option<u32>,
}

/// What is shown of something said: a part of a piece, whole or from one character to another.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub piece: u64,
    pub part: usize,
    pub chars: Option<Range<usize>>,
}

/// What one request makes the sound of.
#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub text: Range<usize>,
    /// Where it is heard from: what comes before gives the voice the sentence.
    pub from: usize,
}

/// A formula to be put into words: its LaTeX, and whether it stands on a line of its own.
pub type Formula = (String, bool);

/// What is said for an answer: one sentence or more on each line, as voices pause at the marks
/// and not at the ends of the lines.
#[derive(Debug, Default)]
pub struct Speech {
    text: Vec<char>,
    /// The place of each character, or none for what is only said.
    places: Vec<Option<Place>>,
    /// How many UTF-16 units come before each character, which is how the server counts, and the
    /// length of all.
    units: Vec<u32>,
    blocks: Vec<Said>,
    /// The ids of the pieces, those that are not said too, in the answer's order.
    pieces: Vec<u64>,
}

#[derive(Debug)]
struct Said {
    text: Range<usize>,
    /// Its pieces, by rank.
    pieces: Range<usize>,
}

type Run = Vec<(char, Option<Place>)>;

fn added(run: &mut Run, text: &str) {
    run.extend(text.chars().map(|c| (c, None)));
}

fn trimmed(run: &[(char, Option<Place>)]) -> &[(char, Option<Place>)] {
    let word = |(c, _): &(char, Option<Place>)| !c.is_whitespace();
    let start = run.iter().position(word).unwrap_or(run.len());
    let end = run.iter().rposition(word).map_or(start, |last| last + 1);
    &run[start..end]
}

/// The formulas of an answer in their order, each once.
pub fn formulas(blocks: &[Block]) -> Vec<Formula> {
    let mut formulas: Vec<Formula> = Vec::new();
    let mut known = std::collections::HashSet::new();
    let said = blocks.iter().filter(|block| !block.silent);
    let pieces = said.flat_map(|block| &block.pieces);
    for part in pieces.flat_map(|piece| &piece.parts) {
        if let Part::Formula { tex, display } = part
            && known.insert((tex, display))
        {
            formulas.push((tex.clone(), *display));
        }
    }
    formulas
}

impl Speech {
    /// What is said for `blocks`, `spoken` giving the words of a formula, or none to read its
    /// LaTeX.
    pub fn new(blocks: &[Block], spoken: impl Fn(&str, bool) -> Option<String>) -> Self {
        let mut speech = Self::default();
        for block in blocks {
            let first = speech.pieces.len();
            let mut run = Run::new();
            for piece in &block.pieces {
                let rank = speech.pieces.len() as u32;
                speech.pieces.push(piece.id);
                if block.silent {
                    continue;
                }
                let own = said(piece, rank, &spoken);
                if block.pieces.len() == 1 {
                    run = own;
                    continue;
                }
                // The cells of a row, those with nothing to say left out.
                let own = trimmed(&own);
                if !own.is_empty() {
                    if !run.is_empty() {
                        added(&mut run, ", ");
                    }
                    run.extend_from_slice(own);
                }
            }
            let start = speech.say(&run);
            if let Some(start) = start {
                speech.blocks.push(Said {
                    text: start..speech.text.len(),
                    pieces: first..speech.pieces.len(),
                });
            }
        }
        let mut units = 0;
        speech.units = Vec::with_capacity(speech.text.len() + 1);
        speech.units.push(0);
        for c in &speech.text {
            units += c.len_utf16() as u32;
            speech.units.push(units);
        }
        speech
    }

    /// Adds each line of `run`, its blanks made one, its end marked. Where the first starts, unless
    /// nothing is said.
    fn say(&mut self, run: &[(char, Option<Place>)]) -> Option<usize> {
        let mut start = None;
        for written in run.split(|(c, _)| *c == '\n') {
            let line = tidied(written);
            let sentence = trimmed(&line);
            if sentence.is_empty() {
                continue;
            }
            if !self.text.is_empty() {
                self.push('\n', None);
            }
            start.get_or_insert(self.text.len());
            let first = self.text.len();
            for (c, place) in sentence {
                self.push(*c, *place);
            }
            if !words::ends_sentence(&self.text[first..]) {
                self.push('.', None);
            }
        }
        start
    }

    fn push(&mut self, c: char, place: Option<Place>) {
        self.text.push(c);
        self.places.push(place);
    }

    pub fn text(&self, range: Range<usize>) -> String {
        self.text[range].iter().collect()
    }

    pub(super) fn chars(&self, range: Range<usize>) -> &[char] {
        &self.text[range]
    }

    /// In characters, as every position here.
    pub fn len(&self) -> usize {
        self.text.len()
    }

    /// Nothing of the answer is said: it is empty, or all of it is code that is skipped.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// What to ask for, one after the other, to hear all from `at` on.
    pub fn chunks(&self, at: usize) -> Vec<Chunk> {
        let start = words::sentence_start(&self.text, at);
        let spans = words::split(&self.text[start..], super::LONGEST_TEXT).into_iter();
        let spans = spans.map(|span| start + span.start..start + span.end);
        // The sentence before the word may fill a request of its own: nobody hears it.
        let spans = spans.filter(|span| span.end > at);
        spans
            .map(|text| Chunk {
                from: at.max(text.start),
                text,
            })
            .collect()
    }

    /// The word that holds `at`, or the next one.
    pub fn word_at(&self, at: usize) -> Range<usize> {
        words::word_at(&self.text, at)
    }

    /// The UTF-16 units of `range`, as the server counts.
    pub fn units(&self, range: Range<usize>) -> usize {
        (self.units[range.end] - self.units[range.start]) as usize
    }

    /// The character after `units` UTF-16 units from `start`; the last one's end past them.
    pub fn after_units(&self, start: usize, units: usize) -> usize {
        let wished = self.units[start] as usize + units;
        let at = self
            .units
            .partition_point(|before| (*before as usize) < wished);
        at.min(self.text.len())
    }

    /// The pieces of the paragraph said at `at`.
    pub fn block_at(&self, at: usize) -> &[u64] {
        let next = self.blocks.partition_point(|block| block.text.start <= at);
        let block = next.checked_sub(1).map(|block| &self.blocks[block]);
        block.map_or(&[], |block| &self.pieces[block.pieces.clone()])
    }

    /// Where what is said in `range` is shown.
    pub fn shown(&self, range: Range<usize>) -> Vec<Shown> {
        let mut shown: Vec<Shown> = Vec::new();
        for place in self.places[range].iter().flatten() {
            let piece = self.pieces[place.piece as usize];
            let part = place.part as usize;
            let chars = place.at.map(|at| at as usize..at as usize + 1);
            match shown.last_mut() {
                Some(last) if last.piece == piece && last.part == part => {
                    if let (Some(known), Some(more)) = (&mut last.chars, chars) {
                        known.start = known.start.min(more.start);
                        known.end = known.end.max(more.end);
                    }
                }
                _ => shown.push(Shown { piece, part, chars }),
            }
        }
        shown
    }

    /// The word said for the character `at` of a `part` of the piece `id`: that word, else the next
    /// one said of the same piece.
    pub fn said_at(&self, id: u64, part: usize, at: usize) -> Option<usize> {
        let rank = self.pieces.iter().position(|piece| *piece == id)?;
        let (part, at) = (part as u32, at as u32);
        let from = self.places.iter().position(|place| {
            place.is_some_and(|place| {
                place.piece as usize == rank
                    && (place.part > part
                        || place.part == part && place.at.is_none_or(|own| own >= at))
            })
        })?;
        Some(self.word_at(from).start)
    }

    /// The same, or else the first word said after that piece: where "read from here" starts.
    pub fn said_from(&self, id: u64, part: usize, at: usize) -> Option<usize> {
        if let Some(here) = self.said_at(id, part, at) {
            return Some(here);
        }
        let rank = self.pieces.iter().position(|piece| *piece == id)?;
        let after = self.blocks.iter().find(|block| block.pieces.start > rank);
        after.map(|block| block.text.start)
    }
}

/// What is said for a piece.
fn said(piece: &Piece, rank: u32, spoken: impl Fn(&str, bool) -> Option<String>) -> Run {
    let mut run = Run::new();
    for (index, part) in piece.parts.iter().enumerate() {
        let part_of = |at: Option<usize>| {
            Some(Place {
                piece: rank,
                part: index as u32,
                at: at.map(|at| at as u32),
            })
        };
        let whole = |run: &mut Run, text: &str| {
            run.extend(text.chars().map(|c| (c, part_of(None))));
        };
        // Words put in place of something shown otherwise are set apart by spaces it lacks.
        let apart = |run: &mut Run, text: &str| {
            run.push((' ', None));
            whole(run, text);
            run.push((' ', None));
        };
        match part {
            Part::Text(text) => {
                let text: Vec<char> = text.chars().collect();
                let mut at = 0;
                while at < text.len() {
                    let keys = words::keys(&text[at..]);
                    if keys.is_empty() {
                        run.push((text[at], part_of(Some(at))));
                        at += 1;
                        continue;
                    }
                    run.push((' ', None));
                    for (index, name) in keys.iter().enumerate() {
                        let sign = part_of(Some(at + index));
                        if index > 0 {
                            run.push((' ', sign));
                        }
                        run.extend(name.chars().map(|c| (c, sign)));
                    }
                    run.push((' ', None));
                    at += keys.len();
                }
            }
            Part::Named(name) => whole(&mut run, name),
            Part::File {
                name,
                line,
                end_line,
            } => {
                whole(&mut run, name);
                match (line, end_line) {
                    (Some(line), Some(end)) => whole(&mut run, &format!(" lines {line} to {end}")),
                    (Some(line), None) => whole(&mut run, &format!(" line {line}")),
                    _ => {}
                }
            }
            Part::Address(link) => apart(&mut run, &words::spoken_address(link)),
            Part::Formula { tex, display } => {
                let words = spoken(tex, *display);
                let words = words.as_deref().unwrap_or(tex).replace('\n', " ");
                if *display {
                    // On a line of its own, it is a sentence of its own.
                    run.push(('\n', None));
                    whole(&mut run, &words);
                    run.push(('\n', None));
                } else {
                    apart(&mut run, &words);
                }
            }
            Part::Break => run.push(('\n', None)),
            Part::Silent => {}
        }
    }
    run
}

/// A line with each run of blanks as one space, and none that was only put in before a mark.
fn tidied(written: &[(char, Option<Place>)]) -> Run {
    let mut line = Run::with_capacity(written.len());
    for (index, (c, place)) in written.iter().enumerate() {
        let after_space = line.last().is_some_and(|(last, _)| *last == ' ');
        if c.is_whitespace() {
            if !after_space {
                line.push((' ', *place));
            } else if place.is_some() {
                // The answer's own space keeps its place.
                line.last_mut().expect("a space").1 = *place;
            }
            continue;
        }
        let next = written.get(index + 1);
        let alone = next.is_none_or(|(next, _)| next.is_whitespace());
        // The answer's own space before a mark stays, as in `prêt ?`: the mark is a word there. So
        // does the one after another mark, between two cells.
        let own = line.last().is_some_and(|(_, place)| place.is_some())
            || line.len() > 1 && words::pauses(line[line.len() - 2].0);
        if words::pauses(*c) && alone && after_space && !own {
            line.pop();
        }
        line.push((*c, *place));
    }
    line
}
