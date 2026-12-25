//! How much is compared to show a patch better than it came. Whoever wrote it chose its lines: past
//! this much the rest of it is shown as it came, for one patch not to hold a processor for minutes.

/// How many pairs of words are compared for one patch: some tenths of a second. The lines after
/// them have no word marked.
const WORDS: usize = 100_000_000;
/// How many pairs of lines are compared for one patch, as long. The changes after them keep their
/// lines as they are, but for those that match at their start and at their end.
const LINES: usize = 100_000_000;

/// What may still be compared for a patch, and whether anybody waits for it.
pub struct Effort<'a> {
    pub(super) words: usize,
    pub(super) lines: usize,
    given_up: &'a (dyn Fn() -> bool + 'a),
}

impl<'a> Effort<'a> {
    /// For a patch that nobody waits for any more once it is `given_up`.
    pub fn until(given_up: &'a (dyn Fn() -> bool + 'a)) -> Self {
        Self {
            words: WORDS,
            lines: LINES,
            given_up,
        }
    }

    pub fn given_up(&self) -> bool {
        (self.given_up)()
    }
}

impl Default for Effort<'_> {
    fn default() -> Self {
        Self::until(&|| false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever wrote a patch may fill it with the dearest lines there are, of 500 words each side.
    #[test]
    fn a_patch_has_the_words_of_a_few_hundred_lines_compared() {
        let effort = Effort::default();
        assert!((100..=1_000).contains(&(effort.words / (500 * 500))));
        // As much for its lines, of which one change has at most 4,000,000 pairs.
        assert!((10..=100).contains(&(effort.lines / 4_000_000)));
    }
}
