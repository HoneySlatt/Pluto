//! The mathematics of an answer (ADR-0104): the LaTeX between `$…$`, `$$…$$`, `\(…\)`, `\[…\]` and in
//! `math` fences, typeset by RaTeX and drawn here.
//!
//! - `find`: where the formulas are, by T3's rules;
//! - `typeset`: RaTeX, and the fence around it;
//! - `raster`: a formula's pixels;
//! - `store`: what is kept from one frame to the next;
//! - `draw`: a formula's place in a line of text.
//!
//! `markdown` asks `events` for a text's Markdown with its formulas, `look` how each shows, and
//! `settle` and `paint` for its place and its drawing.

mod draw;
mod find;
mod raster;
mod store;
#[cfg(test)]
mod tests;
mod typeset;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use eframe::egui;
use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd};

pub(crate) use draw::{Look, Place, Unit, look, paint, settle};

/// The most LaTeX typeset at once, in bytes: twice that of `store::MOST` ordinary formulas. The words
/// around are laid out anew as formulas come, at some 400 bytes a character that egui and the client
/// keep for a time. So the rest stays as it is written, as does all of a text (a paragraph, a table's
/// cell) that has more than this by itself.
pub(crate) const MOST_LATEX: usize = 160 << 10;

/// A formula: its LaTeX, without its delimiters.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Formula {
    pub(crate) tex: String,
    /// On a line of its own (`$$…$$`), rather than among the words (`$…$`).
    pub(crate) display: bool,
}

impl Formula {
    pub(crate) fn new(tex: &str, display: bool) -> Self {
        Self {
            tex: tex.trim().to_owned(),
            display,
        }
    }

    /// How much of its LaTeX counts: one longer than what is typeset is refused, and laid out once.
    pub(crate) fn latex(&self) -> usize {
        self.tex.len().min(typeset::LONGEST)
    }

    /// Its Markdown as T3 copies it.
    pub(crate) fn markdown(&self) -> String {
        match self.display {
            true => format!("\\[\n{}\n\\]\n\n", self.tex),
            false => format!("\\({}\\)", self.tex),
        }
    }

    /// Its Markdown among the words of a plain copy, its line breaks kept: one may end a comment.
    pub(crate) fn written(&self) -> String {
        match self.display {
            true if self.tex.contains(['\n', '%']) => format!("\\[\n{}\n\\]", self.tex),
            true => format!("\\[{}\\]", self.tex),
            false => format!("\\({}\\)", self.tex),
        }
    }

    /// Its Markdown on one line, for the text it is drawn over.
    pub(crate) fn line(&self) -> String {
        let tex = self.tex.replace(['\n', '\r', '\t'], " ");
        match self.display {
            true => format!("\\[{tex}\\]"),
            false => format!("\\({tex}\\)"),
        }
    }
}

/// Whose formulas they are: they leave with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Owner(u64);

impl Owner {
    /// The formulas of a thread, its answers and its files; those of no thread leave as soon as none
    /// is drawn.
    pub(crate) fn thread(id: Option<&str>) -> Self {
        id.map_or_else(Self::default, |id| {
            let mut hasher = DefaultHasher::new();
            id.hash(&mut hasher);
            Self(hasher.finish())
        })
    }
}

/// Tells, in every frame, that a thread is on screen, whichever of its rows are.
pub(crate) fn thread_shown(ctx: &egui::Context, id: &str) {
    ctx.with_plugin::<store::Store, _>(|store| store.show(Owner::thread(Some(id))));
}

/// How many formulas wait for the thread that typesets.
#[cfg(test)]
pub(crate) fn waiting(ctx: &egui::Context) -> usize {
    ctx.plugin_or_default::<store::Store>().lock().waiting()
}

/// How many formulas are kept.
#[cfg(test)]
pub(crate) fn kept(ctx: &egui::Context) -> usize {
    ctx.plugin_or_default::<store::Store>().lock().kept().0
}

/// The Markdown of `text` with its formulas as `InlineMath` and `DisplayMath`; None when it has none.
/// While the text is `streaming`, a formula that ends it waits for what follows: `$5-$` is one, and
/// `$5-$10` two prices.
pub(crate) fn events(text: &str, options: Options, streaming: bool) -> Option<Vec<Event<'static>>> {
    let may_hold = find::may_hold(text);
    if !may_hold && !may_fence(text) {
        return None;
    }
    // Which characters stand for the formulas while the Markdown is parsed: private ones, that no
    // text uses. One that uses all of them has no mathematics.
    let mark = ('\u{f0000}'..='\u{f000f}').find(|mark| !text.contains(*mark))?;
    let placed = may_hold.then(|| find::place(text, options, mark, streaming));
    let (text, formulas) = match placed.flatten() {
        Some(placed) => placed,
        None if may_fence(text) => (text.to_owned(), Vec::new()),
        None => return None,
    };
    let mut found = !formulas.is_empty();
    let mut out = Vec::new();
    let mut in_code = false;
    let mut events = Parser::new_ext(&text, options).into_offset_iter();
    while let Some((mut event, range)) = events.next() {
        match &mut event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if info.split_whitespace().next() == Some("math")
                    && closed(&text, range, streaming) =>
            {
                let mut tex = String::new();
                for (event, _) in events.by_ref() {
                    match event {
                        Event::Text(text) => tex.push_str(&text),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                found = true;
                out.push(Event::Start(Tag::Paragraph));
                out.push(Event::DisplayMath(tex.into()));
                out.push(Event::End(TagEnd::Paragraph));
                continue;
            }
            Event::Start(Tag::CodeBlock(_)) => in_code = true,
            Event::End(TagEnd::CodeBlock) => in_code = false,
            Event::Text(words) if !in_code && words.contains(mark) => {
                for (index, part) in words.split(mark).enumerate() {
                    match formula(&formulas, index, part) {
                        Some(Formula { tex, display }) => {
                            let tex = tex.clone().into();
                            out.push(match display {
                                true => Event::DisplayMath(tex),
                                false => Event::InlineMath(tex),
                            });
                        }
                        None if part.is_empty() => {}
                        None => out.push(Event::Text(part.to_owned().into())),
                    }
                }
                continue;
            }
            _ => {}
        }
        // Where no formula stands after all, such as an address, its LaTeX is back.
        for text in strings(&mut event) {
            if text.contains(mark) {
                let parts = text.split(mark).enumerate();
                *text = parts
                    .map(|(index, part)| match formula(&formulas, index, part) {
                        Some(formula) => formula.line(),
                        None => part.to_owned(),
                    })
                    .collect::<String>()
                    .into();
            }
        }
        out.push(event.into_static());
    }
    found.then_some(out)
}

/// The formula that a part of a text split at the marks stands for: every other one is a number.
fn formula<'f>(formulas: &'f [Formula], index: usize, part: &str) -> Option<&'f Formula> {
    match index % 2 {
        1 => formulas.get(part.parse::<usize>().ok()?),
        _ => None,
    }
}

/// The strings an event carries.
fn strings<'e, 't>(event: &'e mut Event<'t>) -> Vec<&'e mut CowStr<'t>> {
    match event {
        Event::Text(text)
        | Event::Code(text)
        | Event::Html(text)
        | Event::InlineHtml(text)
        | Event::FootnoteReference(text)
        | Event::Start(
            Tag::FootnoteDefinition(text) | Tag::CodeBlock(CodeBlockKind::Fenced(text)),
        ) => {
            vec![text]
        }
        Event::Start(
            Tag::Link {
                dest_url,
                title,
                id,
                ..
            }
            | Tag::Image {
                dest_url,
                title,
                id,
                ..
            },
        ) => vec![dest_url, title, id],
        _ => Vec::new(),
    }
}

fn may_fence(text: &str) -> bool {
    text.contains("math") && (text.contains("```") || text.contains("~~~"))
}

/// Whether the fence at `range` has ended: one still open at the end of the text is code, as in T3.
fn closed(text: &str, range: Range<usize>, streaming: bool) -> bool {
    if !text[range.end..].trim().is_empty() {
        return true;
    }
    let block = text[range.clone()].trim_end();
    let fence = block.chars().next().unwrap_or('`');
    let length = block.chars().take_while(|c| *c == fence).count();
    let last = block.rfind('\n').map(|newline| &block[newline..]);
    let ended = last.is_some_and(|last| {
        let last = last.trim_start_matches(|c: char| c.is_whitespace() || c == '>');
        last.len() >= length && last.chars().all(|c| c == fence)
    });
    // One more character on its line, and it closes nothing.
    ended && (!streaming || text[range.start + block.len()..].contains('\n'))
}
