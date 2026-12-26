//! What is typed and pasted in one terminal, on its way to its program
//! (`terminalInputWriter.ts`). A write that the server would refuse for its length goes in pieces,
//! one a round trip, and what is typed next waits behind it; the rest goes at once. Ctrl+C and
//! Ctrl+D go past what waits, and end it.
//!
//! A long input that stops in the middle is closed, or the program would take what follows for more
//! of it, and the server would hold what others type.

use std::collections::VecDeque;

use uuid::Uuid;
use zeroize::Zeroizing;

/// `TERMINAL_WRITE_MAX_LENGTH`: the most that one write holds, in UTF-16 units.
const LIMIT: usize = 65_536;
/// What a program that asked for it is given around a paste.
pub(super) const PASTE_START: &str = "\x1b[200~";
pub(super) const PASTE_END: &str = "\x1b[201~";

/// The parts of an input that was split (`terminalWritePhase`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Phase {
    Start,
    Continue,
    End,
    /// The rest will not come.
    Abort,
}

impl Phase {
    pub(super) fn name(self) -> &'static str {
        match self {
            Phase::Start => "start",
            Phase::Continue => "continue",
            Phase::End => "end",
            Phase::Abort => "abort",
        }
    }
}

/// One write to send. Its answer goes to [`Input::answered`], with its id.
#[derive(Debug)]
pub(super) struct Write {
    pub(super) id: Uuid,
    /// It may be a password.
    pub(super) data: Zeroizing<String>,
    /// For a part of a split input: which, and whether that is a paste between brackets.
    pub(super) part: Option<(Phase, bool)>,
}

/// An input too long for one write.
struct Split {
    data: Zeroizing<String>,
    /// Where the part on its way ends.
    sent: usize,
    bracketed: bool,
    /// The write on its way.
    write: Uuid,
    step: Step,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Going,
    /// Ctrl+C came: it ends with the part on its way.
    Interrupted,
    /// The write that closes it is on its way.
    Closing,
}

/// What an answer means for the user.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Answer {
    Taken,
    Refused,
    /// A long input ended in the middle, for want of a terminal in sight.
    Stopped,
    /// Of nothing that they wait for: they stopped it themselves, or it closes what stopped.
    Silent,
}

#[derive(Default)]
pub(super) struct Input {
    /// The short writes on their way.
    short: Vec<Uuid>,
    split: Option<Split>,
    /// What waits for the split one, in order.
    waiting: VecDeque<Zeroizing<String>>,
}

impl Input {
    /// Whether something is on its way, or waits.
    pub(super) fn is_busy(&self) -> bool {
        !self.short.is_empty() || self.split.is_some() || !self.waiting.is_empty()
    }

    /// Whether a long input is on its way.
    pub(super) fn is_splitting(&self) -> bool {
        self.split.is_some()
    }

    /// `data` was typed or pasted: the writes that leave now.
    pub(super) fn push(&mut self, data: Zeroizing<String>) -> Vec<Write> {
        if data.is_empty() {
            return Vec::new();
        }
        let interrupts = data.contains(['\x03', '\x04']) && fits(&data);
        let step = self.split.as_ref().map(|split| split.step);
        if interrupts && step != Some(Step::Closing) {
            self.waiting.clear();
            if let Some(split) = &mut self.split {
                split.step = Step::Interrupted;
            }
            return vec![self.short_write(data)];
        }
        self.waiting.push_back(data);
        self.next()
    }

    /// What waits and may leave now.
    fn next(&mut self) -> Vec<Write> {
        let mut writes = Vec::new();
        while self.split.is_none()
            && let Some(data) = self.waiting.pop_front()
        {
            if fits(&data) {
                writes.push(self.short_write(data));
            } else if self.short.is_empty() {
                writes.push(self.start(data));
            } else {
                // The server may take two writes in another order than they were sent.
                self.waiting.push_front(data);
                break;
            }
        }
        writes
    }

    /// The write `id` was taken, or refused. `goes_on` is false when nothing more is to be typed
    /// in the terminal. The writes that leave now, and what the answer means.
    pub(super) fn answered(
        &mut self,
        id: Uuid,
        taken: bool,
        goes_on: bool,
    ) -> (Vec<Write>, Answer) {
        let answer = if taken {
            Answer::Taken
        } else {
            Answer::Refused
        };
        if let Some(at) = self.short.iter().position(|short| *short == id) {
            self.short.swap_remove(at);
            return (self.next(), answer);
        }
        let Some(mut split) = self.split.take_if(|split| split.write == id) else {
            return (Vec::new(), Answer::Silent);
        };
        if split.step == Step::Closing {
            return (self.next(), Answer::Silent);
        }
        if taken && split.sent == split.data.len() {
            return (self.next(), answer);
        }
        if taken && goes_on && split.step == Step::Going {
            let part = part_from(&split.data, split.sent);
            split.sent += part.len();
            let last = split.sent == split.data.len();
            let phase = if last { Phase::End } else { Phase::Continue };
            let data = Zeroizing::new(part.to_owned());
            return (vec![self.part(split, data, phase)], answer);
        }
        let answer = match split.step {
            // What waits was typed after Ctrl+C.
            Step::Interrupted => Answer::Silent,
            _ => {
                // It would be read after a hole.
                self.waiting.clear();
                if taken { Answer::Stopped } else { answer }
            }
        };
        split.step = Step::Closing;
        let end = if split.bracketed { PASTE_END } else { "" };
        let close = self.part(split, Zeroizing::new(end.to_owned()), Phase::Abort);
        (vec![close], answer)
    }

    fn start(&mut self, data: Zeroizing<String>) -> Write {
        let part = Zeroizing::new(part_from(&data, 0).to_owned());
        let split = Split {
            sent: part.len(),
            bracketed: data.starts_with(PASTE_START) && data.ends_with(PASTE_END),
            data,
            write: Uuid::nil(),
            step: Step::Going,
        };
        self.part(split, part, Phase::Start)
    }

    /// `data`, a part of `split`, leaves.
    fn part(&mut self, mut split: Split, data: Zeroizing<String>, phase: Phase) -> Write {
        let id = Uuid::new_v4();
        split.write = id;
        let bracketed = split.bracketed;
        self.split = Some(split);
        Write {
            id,
            data,
            part: Some((phase, bracketed)),
        }
    }

    fn short_write(&mut self, data: Zeroizing<String>) -> Write {
        let id = Uuid::new_v4();
        self.short.push(id);
        Write {
            id,
            data,
            part: None,
        }
    }
}

/// Whether one write holds `data`.
fn fits(data: &str) -> bool {
    // No text has more units than bytes.
    data.len() <= LIMIT || part_from(data, 0).len() == data.len()
}

/// The longest part of `data` from the byte `from` that one write holds (`chunkTerminalWrite`): it
/// ends between two characters, never between the two units of one.
fn part_from(data: &str, from: usize) -> &str {
    let rest = &data[from..];
    let mut units = 0;
    let past = rest.char_indices().find(|(_, character)| {
        units += character.len_utf16();
        units > LIMIT
    });
    past.map_or(rest, |(end, _)| &rest[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(data: &str) -> Zeroizing<String> {
        Zeroizing::new(data.to_owned())
    }

    /// The only write there is, and what it holds.
    #[track_caller]
    fn one(mut writes: Vec<Write>) -> Write {
        assert_eq!(writes.len(), 1, "{writes:?}");
        writes.remove(0)
    }

    #[test]
    fn a_text_is_cut_between_characters() {
        // As JavaScript counts: two units for the emoji, one for the accent.
        assert_eq!(part_from(&"é".repeat(LIMIT + 1), 0).chars().count(), LIMIT);
        let long = format!("{}\u{1F600}b", "a".repeat(LIMIT - 1));
        assert_eq!(part_from(&long, 0).len(), LIMIT - 1);
        assert_eq!(part_from(&long, LIMIT - 1), "\u{1F600}b");
        assert!(fits(&"é".repeat(LIMIT)));
        assert!(!fits(&"é".repeat(LIMIT + 1)));
        assert!(fits(""));
    }

    #[test]
    fn a_long_input_waits_for_the_short_ones_before_it() {
        let mut input = Input::default();
        let first = one(input.push(text("ls\r")));
        assert!(input.push(text(&"a".repeat(LIMIT + 1))).is_empty());
        assert!(input.push(text("b")).is_empty(), "past the long one");
        let (writes, _) = input.answered(first.id, false, true);
        let start = one(writes);
        assert_eq!(start.part, Some((Phase::Start, false)));
        let (writes, _) = input.answered(start.id, true, true);
        let end = one(writes);
        assert_eq!(
            (end.data.as_str(), end.part),
            ("a", Some((Phase::End, false)))
        );
        let (writes, _) = input.answered(end.id, true, true);
        assert_eq!(one(writes).data.as_str(), "b");
        assert!(!input.is_splitting());
    }

    /// What was typed before Ctrl+C goes with it, what is typed after waits for the closing.
    #[test]
    fn ctrl_c_ends_what_waits() {
        let mut input = Input::default();
        let start = one(input.push(text(&"a".repeat(LIMIT * 3))));
        assert!(input.push(text("typed before")).is_empty());
        let interrupt = one(input.push(text("\x03")));
        assert!(input.push(text("ls\r")).is_empty());
        assert!(input.answered(interrupt.id, true, true).0.is_empty());
        let (writes, answer) = input.answered(start.id, true, true);
        assert_eq!(answer, Answer::Silent, "the user stopped it");
        let close = one(writes);
        assert_eq!(
            (close.data.as_str(), close.part),
            ("", Some((Phase::Abort, false)))
        );
        // Read before the closing, it would be more of the paste.
        assert!(input.push(text("\x03")).is_empty());
        // The older server knows no such write, and refuses it.
        let (writes, _) = input.answered(close.id, false, true);
        let texts: Vec<&str> = writes.iter().map(|write| write.data.as_str()).collect();
        assert_eq!(texts, ["ls\r", "\x03"]);
    }

    #[test]
    fn a_late_answer_changes_nothing() {
        let mut input = Input::default();
        let start = one(input.push(text(&"a".repeat(LIMIT * 2))));
        assert!(input.answered(Uuid::new_v4(), true, true).0.is_empty());
        assert!(input.is_busy());
        let (writes, _) = input.answered(start.id, true, true);
        let end = one(writes);
        assert!(input.answered(start.id, true, true).0.is_empty());
        input.answered(end.id, true, true);
        assert!(!input.is_busy());
    }
}
