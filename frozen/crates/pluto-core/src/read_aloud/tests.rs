//! T3's own cases (`readAloud.test.ts`), and what a server or an older setting can say.

use serde_json::{Value, json};

use super::*;
use crate::voice::{Failure, Reason};

mod answers;
mod spoken;
mod timed;

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

/// Where `word` is in `text`, in characters.
fn find(text: &str, word: &str) -> usize {
    text[..text.find(word).expect(word)].chars().count()
}

fn text(text: &str) -> Part {
    Part::Text(text.into())
}

/// A paragraph drawn as the text `id`.
fn paragraph(id: u64, parts: Vec<Part>) -> Block {
    row(vec![Piece { id, parts }])
}

fn row(pieces: Vec<Piece>) -> Block {
    Block {
        pieces,
        silent: false,
    }
}

fn read(blocks: &[Block]) -> Speech {
    Speech::new(blocks, |_, _| None)
}

fn said(speech: &Speech) -> String {
    speech.text(0..speech.len())
}
