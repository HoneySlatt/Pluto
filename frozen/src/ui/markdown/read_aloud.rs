//! An answer read aloud, in its text: what is said of it, as the voice reads it, and the marks on the
//! paragraph and the word being said (`readAloudHighlight.ts`).
//!
//! Each text drawn has a piece of the speech with it, and each of its inlines a part of that piece:
//! what is said knows its place on screen without a search.

use pluto_core::read_aloud::{self, Part, Piece, Shown, Speech, is_bare_address};

use super::*;

#[cfg(test)]
pub(in crate::ui) mod tests;

/// The tint of the paragraph being said, and of its word (`--read-aloud-block`,
/// `--read-aloud-word`).
const PARAGRAPH: f32 = 0.22;
const WORD: f32 = 0.55;

/// What is being read, for the answer it is drawn in.
pub(crate) struct Said {
    speech: Arc<Speech>,
    /// The pieces of the paragraph, then where its word is.
    paragraph: Vec<u64>,
    word: Vec<Shown>,
    /// Where the word was drawn.
    pub(crate) place: Option<Rect>,
    /// The pointer is on a word that a press would read from.
    pub(crate) pointed: bool,
    /// The word that was pressed, in the speech.
    pub(crate) pressed: Option<usize>,
}

/// What a galley's characters are, in its piece of the speech.
pub(super) trait Written {
    fn galley(&self) -> &Galley;
    /// The characters of a part.
    fn part(&self, part: usize) -> Range<usize>;
}

impl Written for Inlines {
    fn galley(&self) -> &Galley {
        &self.galley
    }

    fn part(&self, part: usize) -> Range<usize> {
        let mut range: Option<Range<usize>> = None;
        for (chars, owner) in self.sections() {
            if owner == Some(part) {
                range.get_or_insert(chars.clone()).end = chars.end;
            }
        }
        let range = range.unwrap_or_default();
        match self.source.get(part) {
            Some(inline) => words_of(inline, range),
            None => range,
        }
    }
}

/// The text of a block of code, which is one part.
impl Written for Galley {
    fn galley(&self) -> &Galley {
        self
    }

    fn part(&self, _: usize) -> Range<usize> {
        0..self.text().chars().count()
    }
}

/// The characters of `inline` that it was written with, in those it is drawn with: a chip of code
/// has a blank at each end.
pub(crate) fn words_of(inline: &Inline, drawn: Range<usize>) -> Range<usize> {
    match inline {
        Inline::Code(_) if drawn.len() >= 2 => drawn.start + 1..drawn.end - 1,
        _ => drawn,
    }
}

impl Inlines {
    /// The characters of each section, and the inline it renders.
    fn sections(&self) -> impl Iterator<Item = (Range<usize>, Option<usize>)> {
        let job = &self.galley.job;
        let mut end = 0;
        let sections = job.sections.iter().zip(&self.owners);
        sections.map(move |(section, owner)| {
            let start = end;
            let bytes = section.byte_range.start.0..section.byte_range.end.0;
            end += job.text[bytes].chars().count();
            (start..end, *owner)
        })
    }

    /// The part that holds the character `at` of the galley, and the character of it.
    fn part_at(&self, at: usize) -> Option<(usize, usize)> {
        let holds = |(chars, _): &(Range<usize>, _)| chars.contains(&at);
        let (_, owner) = self.sections().find(holds)?;
        let part = owner?;
        let words = self.part(part);
        Some((part, at.saturating_sub(words.start).min(words.len())))
    }
}

impl Said {
    pub(crate) fn new(speech: Arc<Speech>, word: Option<Range<usize>>) -> Self {
        let paragraph = word.as_ref().map(|word| speech.block_at(word.start));
        Self {
            paragraph: paragraph.unwrap_or_default().to_vec(),
            word: word.map(|word| speech.shown(word)).unwrap_or_default(),
            speech,
            place: None,
            pointed: false,
            pressed: None,
        }
    }

    /// Tints what is said of `piece`, drawn at `pos`: before its text.
    pub(super) fn tint(&mut self, ui: &Ui, pos: Pos2, written: &impl Written, piece: egui::Id) {
        if !self.paragraph.contains(&piece.value()) {
            return;
        }
        let paint = |rects: &[Rect], alpha: f32| {
            let color = theme::alpha(theme::BLUE_500, alpha);
            for rect in rects {
                ui.painter().rect_filled(*rect, 0.0, color);
            }
        };
        let galley = written.galley();
        paint(&boxes(pos, galley, &(0..usize::MAX)), PARAGRAPH);
        for shown in &self.word {
            if shown.piece == piece.value() {
                let rects = boxes(pos, galley, &place(written, shown));
                paint(&rects, WORD);
                // Of a word on two lines, or in two cells, the start is what the eye follows.
                self.place = self.place.or(rects.first().copied());
            }
        }
    }

    /// The pointer over the character `at` of `inlines`: the word there is underlined, and read from
    /// when it is pressed.
    pub(super) fn point(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        pos: Pos2,
        inlines: &Inlines,
        (piece, at): (egui::Id, usize),
    ) {
        let pointer = response.hover_pos();
        let word = inlines.part_at(at).and_then(|(part, at)| {
            let from = self.speech.said_at(piece.value(), part, at)?;
            Some((from, self.speech.shown(self.speech.word_at(from))))
        });
        let (Some(pointer), Some((from, shown))) = (pointer, word) else {
            return;
        };
        let here = shown.iter().filter(|shown| shown.piece == piece.value());
        let rects = here.flat_map(|shown| boxes(pos, &inlines.galley, &place(inlines, shown)));
        let rects: Vec<Rect> = rects.collect();
        // The nearest word is not the one pointed at: past the end of a line there is none.
        if !rects.iter().any(|rect| rect.contains(pointer)) {
            return;
        }
        for rect in rects {
            let line = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 4.0), rect.max);
            let color = theme::alpha(theme::BLUE_500, WORD);
            ui.painter()
                .rect_filled(line.with_max_y(line.top() + 2.0), 0.0, color);
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        self.pointed = true;
        // The second press of a double one selects the word.
        let plain = !ui.input(|i| i.modifiers.any()) && !response.double_clicked();
        if response.clicked() && plain && !response.triple_clicked() {
            self.pressed = Some(from);
        }
    }
}

/// The characters of a galley where a word is shown.
fn place(written: &impl Written, shown: &Shown) -> Range<usize> {
    let part = written.part(shown.part);
    match &shown.chars {
        Some(chars) => part.start + chars.start..(part.start + chars.end).min(part.end),
        None => part,
    }
}

impl Markdown<'_> {
    /// What is said of `text`, block by block, as `show` draws it: its code is shown only when
    /// `skip_code` is set.
    pub(crate) fn said(
        &self,
        ctx: &egui::Context,
        text: &str,
        skip_code: bool,
    ) -> Vec<read_aloud::Block> {
        let (blocks, _) = self.parsed(ctx, text);
        let mut said = Vec::new();
        gather(&blocks, self.id, skip_code, &mut said);
        said
    }
}

/// The id of a table's cell in the speech: that of its text changes as the table scrolls.
pub(super) fn cell_piece(table: egui::Id, row: usize, column: usize) -> egui::Id {
    table.with(("said", row, column))
}

/// Adds what is said of `blocks`, by the ids that `Markdown::blocks` gives them.
fn gather(blocks: &[Block], parent: egui::Id, skip_code: bool, said: &mut Vec<read_aloud::Block>) {
    for (index, block) in blocks.iter().enumerate() {
        gather_block(block, parent.with(index), skip_code, said);
    }
}

fn gather_block(block: &Block, id: egui::Id, skip_code: bool, said: &mut Vec<read_aloud::Block>) {
    let piece = |id: egui::Id, inlines: &[Inline]| Piece {
        id: id.value(),
        parts: inlines.iter().map(part).collect(),
    };
    let mut say = |pieces: Vec<Piece>, silent: bool| {
        said.push(read_aloud::Block { pieces, silent });
    };
    match block {
        Block::Paragraph(inlines) | Block::Heading(_, inlines) => {
            say(vec![piece(id, inlines)], false);
        }
        Block::Code { language, code, .. } => {
            let parts = vec![Part::Text(code.clone())];
            let id = id.with("code").value();
            // A diagram is looked at.
            let silent = skip_code || language.eq_ignore_ascii_case("mermaid");
            say(vec![Piece { id, parts }], silent);
        }
        Block::Table { head, rows, .. } => {
            let head = Some(head).filter(|head| !head.is_empty());
            for (row, cells) in head.into_iter().chain(rows).enumerate() {
                let cells = cells.iter().enumerate();
                let cells = cells.map(|(column, cell)| piece(cell_piece(id, row, column), cell));
                say(cells.collect(), false);
            }
        }
        Block::List { items, .. } => {
            for (number, item) in items.iter().enumerate() {
                gather(item, id.with(number), skip_code, said);
            }
        }
        Block::Quote(blocks) => gather(blocks, id.with("quote"), skip_code, said),
        Block::Alert(_, blocks) => gather(blocks, id.with("alert"), skip_code, said),
        Block::Details {
            summary, blocks, ..
        } => {
            say(vec![piece(id.with("summary"), summary)], false);
            gather(blocks, id.with("details"), skip_code, said);
        }
        Block::Footnotes(list) => gather_block(list, id.with("footnotes"), skip_code, said),
        Block::Group { blocks, .. } => gather(blocks, id, skip_code, said),
        Block::Rule | Block::Anchor(_) | Block::Image(_) => {}
    }
}

/// How an inline is said: one part for each, in the same order.
fn part(inline: &Inline) -> Part {
    match inline {
        // The number of a note, the way back from it, and the box of a task.
        Inline::Text(text, style) if silent(text, style) => Part::Silent,
        Inline::Text(text, style) => match &style.link {
            Some(link) if is_bare_address(text, link) => Part::Address(link.clone()),
            _ => Part::Text(text.clone()),
        },
        Inline::Code(code) => Part::Text(code.clone()),
        Inline::File(file) => Part::File {
            name: md_links::basename(&file.path).to_owned(),
            line: file.line,
            end_line: file.end_line,
        },
        Inline::Citation(citation) => Part::Named(citation.label()),
        Inline::Context { label, .. } => Part::Named(label.clone()),
        Inline::Math(formula, _) => Part::Formula {
            tex: formula.tex.clone(),
            display: formula.display,
        },
        Inline::Break => Part::Break,
        Inline::Image(_) => Part::Silent,
    }
}

fn silent(text: &str, style: &Style) -> bool {
    let note = |link: &String| link.starts_with("#user-content-fn");
    style.link.as_ref().is_some_and(note) || matches!(text, "☑ " | "☐ ")
}

/// Where the character `at` of a galley that copies by `recipe` is in the speech: its piece, the part
/// of it, and the character of that part.
pub(crate) fn place_of(recipe: &md_copy::Recipe, at: usize) -> (u64, usize, usize) {
    let piece = recipe.piece.value();
    let part = recipe.segments.iter().position(|(range, _)| at < range.end);
    match part {
        Some(part) => {
            let (range, inline) = &recipe.segments[part];
            let words = words_of(inline, range.clone());
            (piece, part, at.saturating_sub(words.start))
        }
        // A block of code is one part.
        None => (piece, 0, at),
    }
}
