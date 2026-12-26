//! Where the words of a search are in the drawn text of a message. The server found the message by
//! its own rule and does not say where in it: here its words are compared in lowercase and without
//! their accents, and what is marked is where most of them are closest together.

use std::collections::HashMap;
use std::ops::Range;

use crate::ui::command_menu::fold_letter;

/// The words this far apart are not one passage: only the first is marked.
const LONGEST: usize = 200;
/// A word this short is only looked for at the start of a word, as the server does.
const SHORT: usize = 2;

/// `text` as it is compared, each letter with the character of `text` it comes from.
fn folded(text: &str) -> Vec<(char, usize)> {
    let mut out = Vec::with_capacity(text.len());
    let mut letters = String::new();
    let mut chars = text.chars().enumerate().peekable();
    while let Some((at, c)) = chars.next() {
        // A break of the layout alone, which a word may hold.
        if c == '\u{200B}' {
            chars.next_if(|(_, next)| *next == '\n');
            continue;
        }
        letters.clear();
        match c {
            '’' | '‘' => letters.push('\''),
            _ => fold_letter(c, &mut letters),
        }
        out.extend(letters.chars().map(|letter| (letter, at)));
    }
    out
}

/// The words of `query`, whose quotes only ask the server for the words as they follow each other.
fn words(query: &str) -> Vec<Vec<char>> {
    let mut words: Vec<Vec<char>> = Vec::new();
    for word in query.split_whitespace() {
        let word = word.trim_matches(['"', '“', '”', '«', '»']);
        let word: Vec<char> = folded(word).into_iter().map(|(letter, _)| letter).collect();
        if !word.is_empty() && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

/// A word of the query met in a text: which, and the letters it takes.
struct Hit {
    word: usize,
    letters: Range<usize>,
}

fn hits(text: &[(char, usize)], words: &[Vec<char>]) -> Vec<Hit> {
    let starts_word = |at: usize| at == 0 || !text[at - 1].0.is_alphanumeric();
    let mut hits = Vec::new();
    for at in 0..text.len() {
        for (word, letters) in words.iter().enumerate() {
            let end = at + letters.len();
            let here = end <= text.len()
                && text[at..end].iter().zip(letters).all(|((c, _), w)| c == w)
                && (letters.len() > SHORT || starts_word(at));
            if here {
                hits.push(Hit {
                    word,
                    letters: at..end,
                });
            }
        }
    }
    hits
}

/// The hits closest together among those that hold every word met, by their places in `hits`; and
/// how many words that is.
fn closest(hits: &[Hit]) -> Option<(usize, Range<usize>)> {
    let met: std::collections::HashSet<usize> = hits.iter().map(|hit| hit.word).collect();
    let mut held: HashMap<usize, usize> = HashMap::new();
    let mut first = 0;
    let mut best: Option<Range<usize>> = None;
    let span = |range: &Range<usize>| {
        hits[range.end - 1]
            .letters
            .end
            .saturating_sub(hits[range.start].letters.start)
    };
    for (last, hit) in hits.iter().enumerate() {
        *held.entry(hit.word).or_default() += 1;
        while held.len() == met.len() {
            let range = first..last + 1;
            if best.as_ref().is_none_or(|best| span(&range) < span(best)) {
                best = Some(range);
            }
            let word = hits[first].word;
            first += 1;
            if let Some(count) = held.get_mut(&word) {
                *count -= 1;
                if *count == 0 {
                    held.remove(&word);
                }
            }
        }
    }
    best.map(|best| (met.len(), best))
}

/// What to mark for `query` in a message drawn as these texts: the place of a text, and the
/// characters of it. None when no word shows: an address, or a formula once typeset.
pub(crate) fn find<'a>(
    texts: impl Iterator<Item = &'a str>,
    query: &str,
) -> Option<(usize, Range<usize>)> {
    let words = words(query);
    let passages = texts.enumerate().filter_map(|(place, text)| {
        let letters = folded(text);
        let hits = hits(&letters, &words);
        let (count, range) = closest(&hits)?;
        let (first, last) = (&hits[range.start], &hits[range.end - 1]);
        let end = |hit: &Hit| letters[hit.letters.end - 1].1 + 1;
        let start = letters[first.letters.start].1;
        let span = end(last) - start;
        let marked = start..end(if span > LONGEST { first } else { last });
        Some(((std::cmp::Reverse(count), span), (place, marked)))
    });
    // The first of the best ones.
    let best = passages.min_by_key(|(rank, _)| *rank);
    best.map(|(_, passage)| passage)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words found, as they are written.
    fn found(texts: &[&str], query: &str) -> Option<(usize, String)> {
        let (place, range) = find(texts.iter().copied(), query)?;
        let words = texts[place].chars().skip(range.start).take(range.len());
        Some((place, words.collect()))
    }

    #[test]
    fn the_words_are_found_as_they_are_written() {
        for (texts, query, wanted) in [
            // Whatever their case, their accents, their order.
            (
                &["Une fois", "Crêpes à Osaka."][..],
                "osaka crepes",
                Some((1, "Crêpes à Osaka")),
            ),
            (&["RÉSUMÉ"], "résumé", Some((0, "RÉSUMÉ"))),
            (&["Cre\u{302}pes"], "crêpes", Some((0, "Cre\u{302}pes"))),
            (&["un œuf"], "oeuf", Some((0, "œuf"))),
            (&["l’hôtel"], "l'hotel", Some((0, "l’hôtel"))),
            (&["at the end"], "\"the end\"", Some((0, "the end"))),
            // Where most of them are, and closest together.
            (
                &["osaka", "kyoto", "from osaka to kyoto"],
                "osaka kyoto",
                Some((2, "osaka to kyoto")),
            ),
            (
                &["osaka, far from kyoto", "osaka kyoto"],
                "kyoto osaka",
                Some((1, "osaka kyoto")),
            ),
            (
                &["osaka osaka kyoto"],
                "osaka kyoto",
                Some((0, "osaka kyoto")),
            ),
            (&["osaka"], "osaka nara", Some((0, "osaka"))),
            // A short word starts one.
            (&["voilà à Nara"], "à", Some((0, "à"))),
            (&["voilà"], "a", None),
            // A break that only the layout has.
            (&["osa\u{200B}\nka"], "osaka", Some((0, "osa\u{200B}\nka"))),
            (&["nothing"], "osaka", None),
            (&[""], "osaka", None),
            (&[], "osaka", None),
            (&["osaka"], "\"\"", None),
        ] {
            let wanted = wanted.map(|(place, words): (usize, &str)| (place, words.to_owned()));
            assert_eq!(found(texts, query), wanted, "{query:?} in {texts:?}");
        }
    }

    #[test]
    fn words_far_apart_are_not_one_passage() {
        let text = format!("osaka {} kyoto", "far ".repeat(100));
        assert_eq!(found(&[&text], "kyoto osaka"), Some((0, "osaka".into())));
    }

    /// A pasted log is searched in one go, whatever is asked of it.
    #[test]
    fn a_huge_text_is_searched_at_once() {
        let text = "a b ".repeat(200_000);
        let query = "a b ".repeat(50);
        let began = std::time::Instant::now();
        assert_eq!(found(&[&text], &query), Some((0, "a b".into())));
        assert!(
            began.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            began.elapsed()
        );
    }
}
