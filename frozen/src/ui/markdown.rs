//! Assistant markdown (`ChatMarkdown.tsx` + `.chat-markdown` CSS): block
//! margins collapse like CSS, inline code gets its padded chip, fenced code
//! uses the pierre-dark highlighter, tables use the 12px compact layout.
//! File references become file chips and external links lead with their
//! site's icon (`md_links`). GitHub alerts (`> [!NOTE]`), footnotes and
//! bare URLs follow remark-gfm and `markdownGithubAlerts.ts`; answers keep
//! the sanitized HTML of `md_html` (`<details>` as a disclosure), user
//! messages show HTML as typed.
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, Galley, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
    text::LayoutJob,
};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::highlight::Highlighter;
use crate::theme::{self, Weight, font};
use crate::ui::attachments::MediaState;
use crate::ui::citations::{self, Citation};
use crate::ui::math::{self, Formula};
use crate::ui::md_copy;
use crate::ui::md_links::{self, FileRef};
use crate::ui::settings_parts::{follow_keyboard, show_focus};
use crate::ui::timeline_view::BlockTop;
use crate::ui::{in_view, widgets};

pub(crate) mod read_aloud;
mod strangers;
pub(crate) use strangers::Strangers;

const BODY: f32 = 14.0;
const BODY_LINE: f32 = 22.75; // 14px × 1.625
const BLOCK_MARGIN: f32 = 10.4; // .65rem
const INFO_FOREGROUND: Color32 = Color32::from_rgb(81, 162, 255);

#[derive(Clone, Debug, Default)]
pub(crate) struct Style {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) strike: bool,
    pub(crate) link: Option<String>,
    /// Inside a `<script>` or `<style>`, whose text the sanitizer drops.
    pub(crate) hidden: bool,
    /// A footnote mark: smaller, semibold and raised (`sup`).
    pub(crate) superscript: bool,
    /// The names of characters that would not show, in a stranger's text.
    pub(crate) named: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Inline {
    Text(String, Style),
    Code(String),
    /// A file reference, drawn as a chip.
    File(FileRef),
    /// An assistant citation link, drawn as its chip.
    Citation(Citation),
    /// A context chip of a kind (a terminal excerpt, a skill…) and its label.
    Context {
        kind: String,
        label: String,
        id: String,
    },
    /// An image among a stranger's words, set apart from them before it is drawn.
    Image(Picture),
    /// A formula of an answer.
    Math(Arc<Formula>, Style),
    Break,
}

/// Inline code that names a file becomes its chip
/// (`resolveInlineCodeFileLinkMeta`).
fn code_inline(code: &str) -> Inline {
    if strangers::reading() {
        return Inline::Code(code.to_owned());
    }
    md_links::inline_code_candidate(code)
        .and_then(|candidate| md_links::parse_file_link(&candidate))
        .map_or_else(|| Inline::Code(code.to_owned()), Inline::File)
}

/// The words of a link whose events follow, for a chip, whose label holds no backslash: a formula as
/// its LaTeX between dollars.
fn link_label(events: &[Event]) -> String {
    let inside = events
        .iter()
        .take_while(|event| !matches!(event, Event::End(TagEnd::Link)));
    let words = inside.map(|event| match event {
        Event::Text(text) | Event::Code(text) => text.to_string(),
        Event::InlineMath(tex) | Event::DisplayMath(tex) => format!("${}$", tex.trim()),
        _ => String::new(),
    });
    words.collect()
}

/// A link drawn as a chip: an assistant citation, a context reference
/// (labelled by the link's text from `events`) or a file reference.
fn link_chip(href: &str, events: &[Event]) -> Option<Inline> {
    if strangers::reading() {
        return None;
    }
    // A link to another thread (`t3-thread://v1/<id>`): its chip opens it.
    // Pluto draws it as a thread chip, where upstream draws a link with
    // the project's favicon.
    if let Some(id) = href
        .strip_prefix("t3-thread://v1/")
        .filter(|id| !id.is_empty())
    {
        let mut label = link_label(events);
        let id = id.to_owned();
        if label.trim().is_empty() {
            label = id.clone();
        }
        return Some(Inline::Context {
            kind: "thread".into(),
            label: crate::ui::composer_context::sanitize_label(&label, "thread"),
            id,
        });
    }
    if let Some(rest) = href.strip_prefix("t3-context://v1/")
        && let Some((kind, id)) = rest.split_once('/')
    {
        return Some(Inline::Context {
            kind: kind.to_owned(),
            label: crate::ui::composer_context::sanitize_label(&link_label(events), kind),
            id: id.to_owned(),
        });
    }
    citations::parse_href(href)
        .map(Inline::Citation)
        .or_else(|| md_links::parse_file_link(href).map(Inline::File))
}

/// A chip of the inline layout and what a click on it opens.
#[derive(Clone, Debug)]
pub(crate) enum ChipRef {
    File(FileRef),
    Citation(Citation),
    Context {
        kind: String,
        label: String,
        id: String,
    },
}

/// Skips a link's content up to and past its end.
fn skip_link(events: &[Event], index: &mut usize) {
    let mut depth = 0;
    while *index < events.len() {
        let event = &events[*index];
        *index += 1;
        match event {
            Event::Start(Tag::Link { .. }) => depth += 1,
            Event::End(TagEnd::Link) if depth == 0 => break,
            Event::End(TagEnd::Link) => depth -= 1,
            _ => {}
        }
    }
}

/// Every file reference's path, for the chips' disambiguating suffixes.
fn collect_files(blocks: &[Block], out: &mut Vec<String>) {
    let inlines = |inlines: &[Inline], out: &mut Vec<String>| {
        for inline in inlines {
            if let Inline::File(file) = inline {
                out.push(file.path.clone());
            }
        }
    };
    for block in blocks {
        match block {
            Block::Paragraph(i) | Block::Heading(_, i) => inlines(i, out),
            Block::List { items, .. } => items.iter().for_each(|item| collect_files(item, out)),
            Block::Quote(blocks) | Block::Alert(_, blocks) | Block::Group { blocks, .. } => {
                collect_files(blocks, out)
            }
            Block::Footnotes(list) => collect_files(std::slice::from_ref(list.as_ref()), out),
            Block::Details {
                summary, blocks, ..
            } => {
                inlines(summary, out);
                collect_files(blocks, out);
            }
            Block::Table { head, rows, .. } => {
                head.iter().for_each(|cell| inlines(cell, out));
                rows.iter().flatten().for_each(|cell| inlines(cell, out));
            }
            Block::Code { .. } | Block::Rule | Block::Image(_) | Block::Anchor(_) => {}
        }
    }
}

/// A message's blocks and its file chips' suffixes (`Markdown::parsed`).
type Parsed = (Arc<Vec<Block>>, Arc<HashMap<String, String>>);

#[derive(Clone, Debug)]
enum Block {
    Paragraph(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Code {
        language: String,
        code: String,
        /// The info string after the language (`title="…"`, a file name).
        meta: String,
        /// Its place in a longer block, cut in a stranger's text.
        part: Option<CodePart>,
    },
    Table {
        alignments: Vec<Alignment>,
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Quote(Vec<Block>),
    /// A GitHub alert (`> [!NOTE]`): its kind's title over ordinary text.
    Alert(&'static str, Vec<Block>),
    /// `<details>` (`MarkdownDetails`): a disclosure under its summary.
    Details {
        summary: Vec<Inline>,
        open: bool,
        blocks: Vec<Block>,
    },
    Rule,
    /// `section[data-footnotes]`: the definitions' list, set apart under a
    /// rule in small muted text.
    Footnotes(Box<Block>),
    /// A fragment target (`user-content-<id>`) at the next block's top: a
    /// heading's slug, a footnote definition's `fn-<label>`.
    Anchor(String),
    /// An image alone in its paragraph (`markStandaloneImages`). Within a line of text, an answer's
    /// keeps its alt text, and a stranger's stands on a line of its own.
    Image(Picture),
    /// Neighbours held together in a stranger's text, so that those out of view cost nothing
    /// (`strangers`): with this space between them, or their own margins.
    Group {
        blocks: Vec<Block>,
        gap: Option<f32>,
    },
}

/// An image as its text names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Picture {
    src: String,
    alt: String,
    /// Where the link that holds it leads, in a stranger's text.
    link: Option<String>,
}

#[derive(Clone, Debug)]
struct CodePart {
    first: bool,
    last: bool,
    /// The whole block's text, for its copy.
    whole: Arc<str>,
}

/// How deep tags and `<details>` nest before deeper levels join their parent. The parser and the
/// renderer recurse once a level, and an answer may nest 100,000 quotes (`>>>>…`); a list level
/// takes two or three tags (the list, the item, its paragraph).
const MAX_NESTING: usize = 32;

/// The Markdown of answers, messages and files.
pub(super) const MARKDOWN: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_GFM)
    .union(Options::ENABLE_FOOTNOTES);

/// `text` as it is, without mathematics.
fn parse_with(text: &str, line_breaks: bool) -> Vec<Block> {
    parse_events(Parser::new_ext(text, MARKDOWN).collect(), line_breaks)
}

/// With `line_breaks`, every line break is a break (`remark-breaks`, the
/// `lineBreaks` of user messages).
fn parse_events(events: Vec<Event>, line_breaks: bool) -> Vec<Block> {
    let events: Vec<Event> = events
        .into_iter()
        .map(|event| match event {
            Event::SoftBreak if line_breaks => Event::HardBreak,
            event => event,
        })
        .collect();
    let events = flatten_deep_nesting(events);
    // User messages show HTML as typed; answers and strangers' text parse the sanitized tags.
    RAW_HTML.set(!line_breaks || strangers::reading());
    FOOTNOTES.with_borrow_mut(Footnotes::clear);
    TASK_COUNT.set(0);
    let mut index = 0;
    let mut blocks = parse_blocks(&events, &mut index, None);
    // `remark-gfm`'s footnotes section: a rule, then the definitions in the
    // order of their first reference.
    let mut definitions = FOOTNOTES.with_borrow_mut(Footnotes::take);
    if !definitions.is_empty() {
        definitions.sort_by_key(|(number, _)| *number);
        blocks.push(Block::Footnotes(Box::new(Block::List {
            start: Some(1),
            items: definitions
                .into_iter()
                .map(|(_, (label, mut blocks))| {
                    blocks.insert(0, Block::Anchor(format!("fn-{label}")));
                    // The back-reference closes the definition's last paragraph.
                    let backref = Inline::Text(
                        "\u{21a9}".into(),
                        Style {
                            link: Some(format!("#user-content-fnref-{label}")),
                            bold: true,
                            ..Style::default()
                        },
                    );
                    match blocks.last_mut() {
                        Some(Block::Paragraph(inlines)) => {
                            inlines.push(Inline::Text(" ".into(), Style::default()));
                            inlines.push(backref);
                        }
                        _ => blocks.push(Block::Paragraph(vec![backref])),
                    }
                    blocks
                })
                .collect(),
        })));
    }
    autolink_blocks(&mut blocks);
    heading_anchors(
        &mut blocks,
        &mut HashMap::new(),
        &mut std::collections::HashSet::new(),
    );
    blocks
}

/// `githubHeadingSlug`: GitHub's heading anchor, so `[Setup](#setup)`
/// table-of-contents links find their heading.
fn heading_slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '_' | ' ' | '-'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// `rehypeHeadingIds`: an anchor before each heading, deduplicated in
/// document order (`setup`, `setup-1`…).
fn heading_anchors(
    blocks: &mut Vec<Block>,
    next: &mut HashMap<String, usize>,
    taken: &mut std::collections::HashSet<String>,
) {
    // Built anew: an insertion moves all that follows, and a text may hold 100,000 headings.
    let mut out = Vec::with_capacity(blocks.len());
    for mut block in std::mem::take(blocks) {
        // The first reference to a footnote is its back-reference's target.
        if let Block::Paragraph(inlines) | Block::Heading(_, inlines) = &block {
            let refs = inlines
                .iter()
                .filter_map(|i| match i {
                    Inline::Text(_, style) => {
                        style.link.as_deref()?.strip_prefix("#user-content-fn-")
                    }
                    _ => None,
                })
                .map(|label| format!("fnref-{label}"))
                .filter(|id| taken.insert(id.clone()));
            out.extend(refs.map(Block::Anchor));
        }
        match &mut block {
            Block::Heading(_, inlines) => {
                let slug = heading_slug(&plain(inlines));
                if !slug.is_empty() {
                    let mut count = next.get(&slug).copied().unwrap_or(0);
                    let mut id = slug.clone();
                    while taken.contains(&id) {
                        count += 1;
                        id = format!("{slug}-{count}");
                    }
                    next.insert(slug, count);
                    taken.insert(id.clone());
                    out.push(Block::Anchor(id));
                }
            }
            Block::List { items, .. } => {
                for item in items {
                    heading_anchors(item, next, taken);
                }
            }
            Block::Quote(children) | Block::Alert(_, children) => {
                heading_anchors(children, next, taken)
            }
            Block::Details { blocks, .. } => heading_anchors(blocks, next, taken),
            Block::Footnotes(list) => {
                if let Block::List { items, .. } = list.as_mut() {
                    for item in items {
                        heading_anchors(item, next, taken);
                    }
                }
            }
            _ => {}
        }
        out.push(block);
    }
    *blocks = out;
}

/// The anchors drawn this frame and the last, by message: where a
/// fragment link scrolls to.
#[derive(Clone, Default)]
struct Anchors {
    frame: u64,
    current: Vec<(egui::Id, String, Rect)>,
    previous: Vec<(egui::Id, String, Rect)>,
}

const ANCHORS: &str = "markdown-anchors";
/// A fragment link clicked this frame, for its message to resolve.
const FRAGMENT: &str = "markdown-fragment";
/// The task marker clicked in a `task_links` document (its index).
pub(crate) const TASK_CLICKED: &str = "markdown-task-clicked";
const TASK_LINK: &str = "pluto-task:";

fn register_anchor(ctx: &egui::Context, root: egui::Id, id: &str, rect: Rect) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        let anchors = d.get_temp_mut_or_default::<Anchors>(egui::Id::new(ANCHORS));
        if anchors.frame != frame {
            anchors.previous = std::mem::take(&mut anchors.current);
            anchors.frame = frame;
        }
        anchors.current.push((root, id.to_owned(), rect));
    });
}

/// The anchor a `#…` link names; `user-content-` prefixes are ignored.
fn fragment(href: &str) -> Option<String> {
    let fragment = href.strip_prefix('#')?;
    let decoded = pluto_core::media::percent_decode(fragment);
    Some(decoded.trim_start_matches("user-content-").to_owned())
}

/// `findMarkdownFragmentTarget`: `href`'s target, in `root`'s message
/// first, then any drawn.
fn fragment_target(ctx: &egui::Context, root: egui::Id, href: &str) -> Option<Rect> {
    let wanted = fragment(href)?;
    let anchors = ctx.data(|d| d.get_temp::<Anchors>(egui::Id::new(ANCHORS)))?;
    let all = || anchors.current.iter().chain(anchors.previous.iter());
    all()
        .find(|(r, id, _)| *r == root && *id == wanted)
        .or_else(|| all().find(|(_, id, _)| *id == wanted))
        .map(|(_, _, rect)| *rect)
}

thread_local! {
    /// Whether the text being parsed keeps its raw HTML's meaning.
    static RAW_HTML: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Task markers become `pluto-task:N` links (a file's rendered view).
    static TASK_LINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TASK_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static FOOTNOTES: std::cell::RefCell<Footnotes> = std::cell::RefCell::new(Footnotes::default());
}

/// Footnote numbers by label (first reference first), and the definitions.
#[derive(Default)]
struct Footnotes {
    numbers: HashMap<String, usize>,
    definitions: Vec<(String, Vec<Block>)>,
    /// The labels some text refers to: only their definitions show.
    referenced: HashSet<String>,
}

impl Footnotes {
    fn clear(&mut self) {
        *self = Footnotes::default();
    }

    fn number(&mut self, label: &str) -> usize {
        if let Some(number) = self.numbers.get(label) {
            return *number;
        }
        let number = self.numbers.len() + 1;
        self.numbers.insert(label.to_owned(), number);
        number
    }

    fn take(&mut self) -> Vec<(usize, (String, Vec<Block>))> {
        let definitions = std::mem::take(&mut self.definitions);
        let referenced = std::mem::take(&mut self.referenced);
        definitions
            .into_iter()
            .filter(|(label, _)| referenced.contains(label))
            .map(|(label, blocks)| (self.number(&label), (label, blocks)))
            .collect()
    }
}

/// A footnote reference: its number raised, link-colored (`sup > a`).
fn footnote_reference(label: &str) -> Inline {
    let number = FOOTNOTES.with_borrow_mut(|f| f.number(label));
    FOOTNOTES.with_borrow_mut(|f| f.referenced.insert(label.to_owned()));
    Inline::Text(
        number.to_string(),
        Style {
            link: Some(format!("#user-content-fn-{label}")),
            superscript: true,
            ..Style::default()
        },
    )
}

/// `GITHUB_ALERT_PRESENTATIONS`' labels by kind.
fn alert_kind(kind: pulldown_cmark::BlockQuoteKind) -> &'static str {
    use pulldown_cmark::BlockQuoteKind;
    match kind {
        BlockQuoteKind::Note => "note",
        BlockQuoteKind::Tip => "tip",
        BlockQuoteKind::Important => "important",
        BlockQuoteKind::Warning => "warning",
        BlockQuoteKind::Caution => "caution",
    }
}

/// An HTML tag met among inline events: text and links keep going, the
/// allowed tags set the style; code and kbd gather their text.
fn inline_html(html: &str, style: &mut Style, out: &mut Vec<Inline>, code: &mut Option<String>) {
    use crate::ui::md_html::{Token, safe_href, tokens};
    if !RAW_HTML.get() {
        out.push(Inline::Text(html.to_owned(), style.clone()));
        return;
    }
    for token in tokens(html) {
        match &token {
            Token::Text(_) if style.hidden => {}
            Token::Text(text) => match code {
                Some(code) => code.push_str(text),
                None => out.push(Inline::Text(text.clone(), style.clone())),
            },
            Token::Open { name, .. } => match name.as_str() {
                "script" | "style" => style.hidden = true,
                "br" => out.push(Inline::Break),
                "b" | "strong" => style.bold = true,
                "i" | "em" => style.italic = true,
                "s" | "del" | "strike" => style.strike = true,
                "code" | "kbd" | "samp" => *code = Some(String::new()),
                "a" => {
                    if let Some(href) = token.attribute("href").filter(|h| safe_href(h)) {
                        style.link = Some(href.to_owned());
                    }
                }
                "img" if strangers::reading() => {
                    let alt = token.attribute("alt").unwrap_or_default();
                    if let Some(src) = token.attribute("src").filter(|src| !src.is_empty()) {
                        out.push(Inline::Image(Picture {
                            src: src.to_owned(),
                            alt: alt.to_owned(),
                            link: style.link.clone(),
                        }));
                    }
                }
                "img" => {
                    if let Some(alt) = token.attribute("alt").filter(|a| !a.is_empty()) {
                        out.push(Inline::Text(alt.to_owned(), style.clone()));
                    }
                }
                _ => {}
            },
            Token::Close(name) => match name.as_str() {
                "script" | "style" => style.hidden = false,
                "b" | "strong" => style.bold = false,
                "i" | "em" => style.italic = false,
                "s" | "del" | "strike" => style.strike = false,
                "a" => style.link = None,
                "code" | "kbd" | "samp" => {
                    if let Some(text) = code.take() {
                        out.push(Inline::Code(text));
                    }
                }
                _ => {}
            },
        }
    }
}

/// A raw HTML block that is not a disclosure: its paragraphs, headings and
/// images, the other tags dropped.
fn html_blocks(html: &str, blocks: &mut Vec<Block>) {
    use crate::ui::md_html::{Token, tokens};
    let mut inlines = Vec::new();
    let mut style = Style::default();
    let mut code = None;
    let mut heading: Option<u8> = None;
    let flush = |inlines: &mut Vec<Inline>, heading: Option<u8>, blocks: &mut Vec<Block>| {
        let empty = inlines.iter().all(|i| match i {
            Inline::Text(t, _) => t.trim().is_empty(),
            Inline::Break => true,
            _ => false,
        });
        if !empty {
            let content = std::mem::take(inlines);
            blocks.push(match heading {
                Some(level) => Block::Heading(level, content),
                None => Block::Paragraph(content),
            });
        }
        inlines.clear();
    };
    for token in tokens(html) {
        let block_tag = |name: &str| {
            matches!(
                name,
                "p" | "div"
                    | "section"
                    | "article"
                    | "center"
                    | "li"
                    | "tr"
                    | "table"
                    | "ul"
                    | "ol"
            )
        };
        match &token {
            Token::Open { name, .. } if block_tag(name) => flush(&mut inlines, heading, blocks),
            Token::Close(name) if block_tag(name) => flush(&mut inlines, heading, blocks),
            Token::Open { name, .. } if name.len() == 2 && name.starts_with('h') => {
                flush(&mut inlines, heading, blocks);
                heading = name[1..].parse().ok().filter(|l| (1..=6).contains(l));
            }
            Token::Close(name) if name.len() == 2 && name.starts_with('h') => {
                flush(&mut inlines, heading, blocks);
                heading = None;
            }
            Token::Open { name, .. } if name == "img" && !strangers::reading() => {
                if let Some(src) = token.attribute("src").filter(|s| !s.is_empty()) {
                    flush(&mut inlines, heading, blocks);
                    blocks.push(Block::Image(Picture {
                        src: src.to_owned(),
                        alt: token.attribute("alt").unwrap_or_default().to_owned(),
                        link: None,
                    }));
                }
            }
            Token::Open { name, attributes } => {
                let tag = format!(
                    "<{name}{}>",
                    attributes
                        .iter()
                        .map(|(k, v)| format!(" {k}=\"{v}\""))
                        .collect::<String>()
                );
                inline_html(&tag, &mut style, &mut inlines, &mut code);
            }
            Token::Close(name) => {
                inline_html(&format!("</{name}>"), &mut style, &mut inlines, &mut code)
            }
            Token::Text(_) if style.hidden => {}
            Token::Text(text) => {
                // Source line breaks inside HTML are spaces.
                let text = text.replace('\n', " ");
                match &mut code {
                    Some(code) => code.push_str(&text),
                    None => inlines.push(Inline::Text(text, style.clone())),
                }
            }
        }
    }
    flush(&mut inlines, heading, blocks);
}

/// A `<details>` opening in `html`: its summary, whether it starts open,
/// and what follows the summary within the same block.
fn details_start(html: &str) -> Option<(Vec<Inline>, bool, String)> {
    let lower = html.to_ascii_lowercase();
    let at = lower.find("<details")?;
    let tag_end = lower[at..].find('>')? + at;
    let open = lower[at..tag_end].contains(" open");
    let rest = &html[tag_end + 1..];
    let rest_lower = rest.to_ascii_lowercase();
    let (summary, after) = match rest_lower.find("<summary") {
        Some(start) => {
            let body_start = rest_lower[start..]
                .find('>')
                .map_or(rest.len(), |e| start + e + 1);
            let body_end = rest_lower[body_start..]
                .find("</summary>")
                .map_or(rest.len(), |e| body_start + e);
            let after = (body_end + "</summary>".len()).min(rest.len());
            (&rest[body_start..body_end], &rest[after..])
        }
        None => ("", rest),
    };
    let mut inlines = Vec::new();
    let mut style = Style::default();
    let mut code = None;
    inline_html(summary, &mut style, &mut inlines, &mut code);
    if inlines.is_empty() {
        inlines.push(Inline::Text("Details".into(), Style::default()));
    }
    Some((inlines, open, after.to_owned()))
}

/// Bare URLs in text become links (remark-gfm's autolink literals): `http`,
/// `https` and `www.`, trailing punctuation left out.
fn autolink(list: &mut Vec<Inline>) {
    autolink_urls(list);
    autolink_emails(list);
}

/// GFM's e-mail literal: `local@domain.tld` links to `mailto:`.
fn autolink_emails(list: &mut Vec<Inline>) {
    let local = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_');
    let domain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let mut out = Vec::with_capacity(list.len());
    for inline in list.drain(..) {
        let Inline::Text(text, style) = &inline else {
            out.push(inline);
            continue;
        };
        if style.link.is_some() || !text.contains('@') {
            out.push(inline);
            continue;
        }
        let mut cursor = 0;
        let mut search = 0;
        while let Some(at) = text[search..].find('@').map(|i| i + search) {
            search = at + 1;
            let start = text[..at]
                .char_indices()
                .rev()
                .take_while(|(_, c)| local(*c))
                .last()
                .map_or(at, |(i, _)| i);
            let mut end = text[at + 1..]
                .find(|c: char| !domain(c))
                .map_or(text.len(), |e| at + 1 + e);
            while text[..end].ends_with('.') {
                end -= 1;
            }
            let host = &text[at + 1..end];
            let valid = start < at
                && start >= cursor
                && !text[..start].ends_with('/')
                && host.contains('.')
                && !host.starts_with('.')
                && !host.ends_with(['-', '_']);
            if !valid {
                continue;
            }
            if start > cursor {
                out.push(Inline::Text(text[cursor..start].to_owned(), style.clone()));
            }
            let address = &text[start..end];
            out.push(Inline::Text(
                address.to_owned(),
                Style {
                    link: Some(format!("mailto:{address}")),
                    ..style.clone()
                },
            ));
            cursor = end;
            search = end;
        }
        if cursor == 0 {
            out.push(inline);
        } else if cursor < text.len() {
            out.push(Inline::Text(text[cursor..].to_owned(), style.clone()));
        }
    }
    *list = out;
}

/// Where a bare `url` ends when the mark of a script that puts no space after it, Chinese, Japanese
/// or Arabic, comes next (`scriptPunctuationAfterAscii`). Past a letter of one of them, the mark may
/// belong to the address.
fn ends_at_mark(url: &str) -> usize {
    let mark = |c: char| {
        matches!(c, '\u{3000}'..='\u{303f}' | '\u{ff00}'..='\u{ffef}' | '،' | '؛' | '؟' | '۔')
            && !c.is_alphanumeric()
    };
    let foreign = url.char_indices().find(|(_, c)| !c.is_ascii_graphic());
    foreign
        .filter(|(_, c)| mark(*c))
        .map_or(url.len(), |(at, _)| at)
}

fn autolink_urls(list: &mut Vec<Inline>) {
    let mut out = Vec::with_capacity(list.len());
    for inline in list.drain(..) {
        let Inline::Text(text, style) = &inline else {
            out.push(inline);
            continue;
        };
        if style.link.is_some() || !(text.contains("http") || text.contains("www.")) {
            out.push(inline);
            continue;
        }
        // Nothing is read twice: a text may be a megabyte of what only starts like an address.
        let mut cursor = 0;
        let mut search = 0;
        let mut starts = ["https://", "http://", "www."].map(|start| (start, text.find(start)));
        loop {
            for (start, at) in &mut starts {
                if at.is_some_and(|at| at < search) {
                    *at = text[search..].find(*start).map(|i| i + search);
                }
            }
            let Some(found) = starts.iter().filter_map(|(_, at)| *at).min() else {
                break;
            };
            // At a word's start only.
            let boundary = found == 0
                || text[..found]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_whitespace() || "(<*_~\"'".contains(c));
            if !boundary {
                search = found + 1;
                continue;
            }
            let end = text[found..]
                .find(|c: char| c.is_whitespace() || c == '<')
                .map_or(text.len(), |e| found + e);
            let end = found + ends_at_mark(&text[found..end]);
            let opened = text[found..end].matches('(').count();
            let mut closed = text[found..end].matches(')').count();
            let mut url_end = end;
            while url_end > found {
                let last = text[..url_end].chars().next_back().unwrap_or(' ');
                let unbalanced_paren = last == ')' && opened < closed;
                if ".,:;!?\"'*_~".contains(last) || unbalanced_paren {
                    url_end -= last.len_utf8();
                    closed -= usize::from(last == ')');
                } else {
                    break;
                }
            }
            let url = &text[found..url_end];
            if !url.contains('.') || url.len() <= "www.".len() + 1 {
                // Nor is any that starts inside it.
                search = end;
                continue;
            }
            if found > cursor {
                out.push(Inline::Text(text[cursor..found].to_owned(), style.clone()));
            }
            let href = if url.starts_with("www.") {
                format!("http://{url}")
            } else {
                url.to_owned()
            };
            out.push(Inline::Text(
                url.to_owned(),
                Style {
                    link: Some(href),
                    ..style.clone()
                },
            ));
            cursor = url_end;
            search = url_end;
        }
        if cursor == 0 {
            out.push(inline);
        } else if cursor < text.len() {
            out.push(Inline::Text(text[cursor..].to_owned(), style.clone()));
        }
    }
    *list = out;
}

fn autolink_blocks(blocks: &mut [Block]) {
    for block in blocks {
        match block {
            Block::Paragraph(list) | Block::Heading(_, list) => autolink(list),
            Block::List { items, .. } => items.iter_mut().for_each(|item| autolink_blocks(item)),
            Block::Quote(children)
            | Block::Alert(_, children)
            | Block::Group {
                blocks: children, ..
            } => autolink_blocks(children),
            Block::Footnotes(list) => autolink_blocks(std::slice::from_mut(list.as_mut())),
            Block::Details {
                summary, blocks, ..
            } => {
                autolink(summary);
                autolink_blocks(blocks);
            }
            Block::Table { head, rows, .. } => {
                head.iter_mut().for_each(autolink);
                rows.iter_mut().flatten().for_each(autolink);
            }
            Block::Code { .. } | Block::Rule | Block::Image(_) | Block::Anchor(_) => {}
        }
    }
}

/// The image of a paragraph holding nothing else (whitespace aside), from
/// just after its start; moves past the paragraph when it is one.
fn standalone_image(events: &[Event], index: &mut usize) -> Option<Block> {
    let blank = |event: &Event| match event {
        Event::Text(t) => t.trim().is_empty(),
        Event::SoftBreak | Event::HardBreak => true,
        _ => false,
    };
    let mut at = *index;
    while events.get(at).is_some_and(blank) {
        at += 1;
    }
    let Some(Event::Start(Tag::Image { dest_url, .. })) = events.get(at) else {
        return None;
    };
    at += 1;
    let alt = alt_text(events, &mut at);
    while events.get(at).is_some_and(blank) {
        at += 1;
    }
    if !matches!(events.get(at), Some(Event::End(TagEnd::Paragraph))) {
        return None;
    }
    *index = at + 1;
    Some(Block::Image(Picture {
        src: dest_url.to_string(),
        alt,
        link: None,
    }))
}

/// What an image is called, from just after its start; moves past its end.
fn alt_text(events: &[Event], index: &mut usize) -> String {
    let mut alt = String::new();
    while let Some(event) = events.get(*index) {
        *index += 1;
        match event {
            Event::End(TagEnd::Image) => break,
            Event::Text(t) | Event::Code(t) => alt.push_str(t),
            _ => {}
        }
    }
    alt
}

fn parse_blocks(events: &[Event], index: &mut usize, until: Option<TagEnd>) -> Vec<Block> {
    parse_blocks_until(events, index, until, 0)
}

/// `events` without the tags nested deeper than `MAX_NESTING`: their content joins the deepest
/// level kept. Every `Start` has its `End`, so a stack of what was kept pairs them.
fn flatten_deep_nesting(events: Vec<Event>) -> Vec<Event> {
    let mut kept: Vec<bool> = Vec::new();
    let mut depth = 0;
    events
        .into_iter()
        .filter(|event| match event {
            Event::Start(_) => {
                let keep = depth < MAX_NESTING;
                depth += usize::from(keep);
                kept.push(keep);
                keep
            }
            Event::End(_) => {
                let keep = kept.pop().unwrap_or(true);
                depth = depth.saturating_sub(usize::from(keep));
                keep
            }
            _ => true,
        })
        .collect()
}

/// Blocks until `until`, or, inside a `<details>`, until the HTML block that
/// closes it. `details_depth` counts the open `<details>` that hold them.
fn parse_blocks_until(
    events: &[Event],
    index: &mut usize,
    until: Option<TagEnd>,
    details_depth: usize,
) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut loose: Vec<Inline> = Vec::new();
    while *index < events.len() {
        let event = &events[*index];
        *index += 1;
        match event {
            Event::End(end) if Some(*end) == until => break,
            Event::Start(Tag::Paragraph) => match standalone_image(events, index) {
                Some(image) => blocks.push(image),
                None => blocks.push(Block::Paragraph(parse_inlines(
                    events,
                    index,
                    TagEnd::Paragraph,
                ))),
            },
            Event::Start(Tag::Heading { level, .. }) => {
                let level_number = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                let inlines = parse_inlines(events, index, TagEnd::Heading(*level));
                blocks.push(Block::Heading(level_number, inlines));
            }
            Event::Start(Tag::List(start)) => {
                let mut items = Vec::new();
                while *index < events.len() {
                    match &events[*index] {
                        Event::Start(Tag::Item) => {
                            *index += 1;
                            items.push(parse_blocks(events, index, Some(TagEnd::Item)));
                        }
                        Event::End(TagEnd::List(_)) => {
                            *index += 1;
                            break;
                        }
                        _ => *index += 1,
                    }
                }
                blocks.push(Block::List {
                    start: *start,
                    items,
                });
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let (language, meta) = match kind {
                    CodeBlockKind::Fenced(info) => {
                        let info = info.trim();
                        let (language, meta) =
                            info.split_once(char::is_whitespace).unwrap_or((info, ""));
                        (language.to_owned(), meta.trim().to_owned())
                    }
                    CodeBlockKind::Indented => (String::new(), String::new()),
                };
                let mut code = String::new();
                while *index < events.len() {
                    let event = &events[*index];
                    *index += 1;
                    match event {
                        Event::Text(t) => code.push_str(t),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                if code.ends_with('\n') {
                    code.pop();
                }
                blocks.push(Block::Code {
                    language: if language.is_empty() {
                        "text".into()
                    } else {
                        language
                    },
                    code,
                    meta,
                    part: None,
                });
            }
            Event::Start(Tag::Table(alignments)) => {
                let mut head = Vec::new();
                let mut rows = Vec::new();
                let mut row: Vec<Vec<Inline>> = Vec::new();
                while *index < events.len() {
                    let event = &events[*index];
                    *index += 1;
                    match event {
                        Event::Start(Tag::TableCell) => {
                            row.push(parse_inlines(events, index, TagEnd::TableCell))
                        }
                        Event::End(TagEnd::TableHead) => head = std::mem::take(&mut row),
                        Event::End(TagEnd::TableRow) => rows.push(std::mem::take(&mut row)),
                        Event::End(TagEnd::Table) => break,
                        _ => {}
                    }
                }
                blocks.push(Block::Table {
                    alignments: alignments.clone(),
                    head,
                    rows,
                });
            }
            Event::Start(Tag::BlockQuote(kind)) => {
                let children = parse_blocks(events, index, Some(TagEnd::BlockQuote(*kind)));
                blocks.push(match kind {
                    Some(kind) => Block::Alert(alert_kind(*kind), children),
                    None => Block::Quote(children),
                });
            }
            Event::Start(Tag::HtmlBlock) => {
                let mut html = String::new();
                while *index < events.len() {
                    let event = &events[*index];
                    *index += 1;
                    match event {
                        Event::Html(t) | Event::Text(t) => html.push_str(t),
                        Event::End(TagEnd::HtmlBlock) => break,
                        _ => {}
                    }
                }
                if !RAW_HTML.get() {
                    blocks.push(Block::Paragraph(vec![Inline::Text(
                        html.trim_end_matches('\n').to_owned(),
                        Style::default(),
                    )]));
                    continue;
                }
                let lower = html.to_ascii_lowercase();
                if details_depth > 0 && !lower.contains("<details") && lower.contains("</details>")
                {
                    let before = &html[..lower.find("</details>").unwrap_or(0)];
                    html_blocks(before, &mut blocks);
                    break;
                }
                match details_start(&html) {
                    Some((summary, open, after)) => {
                        let after_lower = after.to_ascii_lowercase();
                        let mut children = Vec::new();
                        if let Some(close) = after_lower.find("</details>") {
                            html_blocks(&after[..close], &mut children);
                        } else {
                            html_blocks(&after, &mut children);
                            // Past the limit, the blocks that follow stay at this level.
                            if details_depth < MAX_NESTING {
                                children.extend(parse_blocks_until(
                                    events,
                                    index,
                                    until,
                                    details_depth + 1,
                                ));
                            }
                        }
                        blocks.push(Block::Details {
                            summary,
                            open,
                            blocks: children,
                        });
                    }
                    None => html_blocks(&html, &mut blocks),
                }
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let label = label.to_string();
                let children = parse_blocks(events, index, Some(TagEnd::FootnoteDefinition));
                FOOTNOTES.with_borrow_mut(|f| f.definitions.push((label, children)));
            }
            Event::FootnoteReference(label) => {
                loose.push(footnote_reference(label));
            }
            Event::Rule => blocks.push(Block::Rule),
            // Tight list items carry inline content without a paragraph.
            Event::Text(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::SoftBreak
            | Event::HardBreak => {
                *index -= 1;
                loose.extend(parse_inline_run(events, index));
                blocks.push(Block::Paragraph(std::mem::take(&mut loose)));
            }
            Event::Start(Tag::Image { .. }) | Event::InlineHtml(_) if strangers::reading() => {
                *index -= 1;
                loose.extend(parse_inline_run(events, index));
                blocks.push(Block::Paragraph(std::mem::take(&mut loose)));
            }
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. }) => {
                *index -= 1;
                blocks.push(Block::Paragraph(parse_inline_run(events, index)));
            }
            Event::TaskListMarker(done) => {
                let index = TASK_COUNT.get();
                TASK_COUNT.set(index + 1);
                loose.push(Inline::Text(
                    if *done { "☑ " } else { "☐ " }.into(),
                    Style {
                        link: TASK_LINKS.get().then(|| format!("{TASK_LINK}{index}")),
                        ..Style::default()
                    },
                ))
            }
            _ => {}
        }
    }
    blocks
}

/// Inline events until a block boundary (used for tight list items).
fn parse_inline_run(events: &[Event], index: &mut usize) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut style = Style::default();
    let mut html_code: Option<String> = None;
    let mut depth = 0;
    while *index < events.len() {
        match &events[*index] {
            Event::Start(Tag::Emphasis) => style.italic = true,
            Event::Start(Tag::Strong) => style.bold = true,
            Event::Start(Tag::Strikethrough) => style.strike = true,
            Event::Start(Tag::Link { dest_url, .. }) => {
                match link_chip(dest_url, &events[*index + 1..]) {
                    Some(chip) => {
                        *index += 1;
                        skip_link(events, index);
                        out.push(chip);
                        continue;
                    }
                    None => style.link = Some(dest_url.to_string()),
                }
            }
            Event::End(TagEnd::Emphasis) => style.italic = false,
            Event::End(TagEnd::Strong) => style.bold = false,
            Event::End(TagEnd::Strikethrough) => style.strike = false,
            Event::End(TagEnd::Link) => style.link = None,
            Event::Text(_) if style.hidden => {}
            Event::Text(t) => match &mut html_code {
                Some(code) => code.push_str(t),
                None => out.push(Inline::Text(t.to_string(), style.clone())),
            },
            Event::Code(t) => out.push(code_inline(t)),
            Event::InlineMath(t) => put_formula(t, false, &style, &mut out, &mut html_code),
            Event::DisplayMath(t) => put_formula(t, true, &style, &mut out, &mut html_code),
            Event::SoftBreak => out.push(Inline::Text(" ".into(), style.clone())),
            Event::HardBreak => out.push(Inline::Break),
            Event::InlineHtml(t) => inline_html(t, &mut style, &mut out, &mut html_code),
            Event::FootnoteReference(label) => out.push(footnote_reference(label)),
            Event::Start(Tag::Image { dest_url, .. }) if strangers::reading() => {
                *index += 1;
                out.push(Inline::Image(Picture {
                    src: dest_url.to_string(),
                    alt: alt_text(events, index),
                    link: style.link.clone(),
                }));
                continue;
            }
            // A nested list (or any block) ends the item's inline run.
            Event::Start(
                Tag::List(_)
                | Tag::Item
                | Tag::Paragraph
                | Tag::CodeBlock(_)
                | Tag::BlockQuote(_)
                | Tag::Table(_)
                | Tag::Heading { .. },
            ) => break,
            Event::Start(_) => depth += 1,
            Event::End(_) if depth > 0 => depth -= 1,
            _ => break,
        }
        *index += 1;
    }
    clear_around_formulas(out)
}

fn parse_inlines(events: &[Event], index: &mut usize, end: TagEnd) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut style = Style::default();
    let mut html_code: Option<String> = None;
    while *index < events.len() {
        let event = &events[*index];
        *index += 1;
        match event {
            Event::End(e) if *e == end => break,
            Event::Start(Tag::Emphasis) => style.italic = true,
            Event::Start(Tag::Strong) => style.bold = true,
            Event::Start(Tag::Strikethrough) => style.strike = true,
            Event::Start(Tag::Link { dest_url, .. }) => {
                match link_chip(dest_url, &events[*index..]) {
                    Some(chip) => {
                        skip_link(events, index);
                        out.push(chip);
                    }
                    None => style.link = Some(dest_url.to_string()),
                }
            }
            Event::End(TagEnd::Emphasis) => style.italic = false,
            Event::End(TagEnd::Strong) => style.bold = false,
            Event::End(TagEnd::Strikethrough) => style.strike = false,
            Event::End(TagEnd::Link) => style.link = None,
            Event::Text(_) if style.hidden => {}
            Event::Text(t) => match &mut html_code {
                Some(code) => code.push_str(t),
                None => out.push(Inline::Text(t.to_string(), style.clone())),
            },
            Event::Code(t) => out.push(code_inline(t)),
            Event::InlineMath(t) => put_formula(t, false, &style, &mut out, &mut html_code),
            Event::DisplayMath(t) => put_formula(t, true, &style, &mut out, &mut html_code),
            Event::SoftBreak => out.push(Inline::Text(" ".into(), style.clone())),
            Event::HardBreak => out.push(Inline::Break),
            Event::Html(t) | Event::InlineHtml(t) => {
                inline_html(t, &mut style, &mut out, &mut html_code)
            }
            Event::FootnoteReference(label) => out.push(footnote_reference(label)),
            Event::Start(Tag::Image { dest_url, .. }) if strangers::reading() => {
                out.push(Inline::Image(Picture {
                    src: dest_url.to_string(),
                    alt: alt_text(events, index),
                    link: style.link.clone(),
                }));
            }
            _ => {}
        }
    }
    clear_around_formulas(out)
}

/// A formula where the text has come to: HTML's code takes its LaTeX, as it takes words.
fn put_formula(
    tex: &str,
    display: bool,
    style: &Style,
    out: &mut Vec<Inline>,
    html_code: &mut Option<String>,
) {
    let formula = Formula::new(tex, display);
    match html_code {
        _ if style.hidden => {}
        Some(code) => code.push_str(&formula.line()),
        None => out.push(Inline::Math(Arc::new(formula), style.clone())),
    }
}

/// `inlines` without the spaces and line breaks beside a formula that has a line of its own.
fn clear_around_formulas(inlines: Vec<Inline>) -> Vec<Inline> {
    let alone = |inline: &Inline| matches!(inline, Inline::Math(formula, _) if formula.display);
    if !inlines.iter().any(alone) {
        return inlines;
    }
    let mut out: Vec<Inline> = Vec::with_capacity(inlines.len());
    for mut inline in inlines {
        if alone(&inline) {
            loop {
                match out.last_mut() {
                    Some(Inline::Break) => drop(out.pop()),
                    Some(Inline::Text(text, _)) => {
                        text.truncate(text.trim_end().len());
                        if !text.is_empty() {
                            break;
                        }
                        out.pop();
                    }
                    _ => break,
                }
            }
        } else if out.last().is_some_and(alone) {
            match &mut inline {
                Inline::Break => continue,
                Inline::Text(text, _) => {
                    *text = text.trim_start().to_owned();
                    if text.is_empty() {
                        continue;
                    }
                }
                _ => {}
            }
        }
        out.push(inline);
    }
    out
}

struct Inlines {
    galley: Arc<Galley>,
    /// Section index → inline code chip group.
    chips: Vec<Option<usize>>,
    /// Section index → file or citation chip group and its target.
    files: Vec<Option<(usize, ChipRef)>>,
    /// Section index → the icon a link's leading space holds.
    icons: Vec<Option<md_links::LinkIcon>>,
    links: Vec<Option<String>>,
    /// The text size (chip metrics are in em).
    size: f32,
    /// Section index → the inline it renders, and those inlines (copies).
    owners: Vec<Option<usize>>,
    source: Vec<Inline>,
    /// The formulas, and where each stands in the galley.
    units: Vec<math::Unit>,
    places: Arc<[math::Place]>,
    /// How much lower they put the words of its first line.
    drop: f32,
    /// The section of each formula that is not typeset, and why.
    refused: Vec<(usize, Arc<str>)>,
    /// Its links lead where a stranger chose.
    strangers: bool,
}

impl Inlines {
    /// Gives the galley's rows the room of their formulas.
    fn settle(&mut self, ui: &Ui, line_height: f32) {
        let first = |galley: &Galley| galley.rows.first()?.row.glyphs.first().map(|g| g.pos.y);
        let before = first(&self.galley);
        let galley = self.galley.clone();
        (self.galley, self.places) = math::settle(ui.ctx(), galley, &self.units, line_height);
        self.drop = first(&self.galley).zip(before).map_or(0.0, |(y, b)| y - b);
    }

    /// Its text as "Select All" copies it: a formula as it was written, not as its room holds it.
    fn written(&self) -> String {
        let job = &self.galley.job;
        let mut out = String::with_capacity(job.text.len());
        let mut last = None;
        for (section, owner) in job.sections.iter().zip(&self.owners) {
            match owner.and_then(|owner| self.source.get(owner)) {
                Some(Inline::Math(formula, _)) if last != *owner => out += &formula.written(),
                Some(Inline::Math(..)) => {}
                _ => out += &job.text[section.byte_range.start.0..section.byte_range.end.0],
            }
            last = owner.or(last);
        }
        out
    }
}

/// What a click in a text opens.
enum Opened {
    Chip(ChipRef),
    /// The address of a stranger's link.
    Link(String),
}

/// `label` cut with an ellipsis to fit `max_width` in `font` (CSS `truncate`).
fn truncate_label(ui: &Ui, label: &str, font: &egui::FontId, max_width: f32) -> String {
    if widgets::text_width(ui, label, font.clone()) <= max_width {
        return label.to_owned();
    }
    let chars: Vec<char> = label.chars().collect();
    let mut keep = chars.len();
    while keep > 0 {
        keep -= 1;
        let candidate: String = chars[..keep].iter().collect::<String>() + "…";
        if widgets::text_width(ui, &candidate, font.clone()) <= max_width {
            return candidate;
        }
    }
    "…".to_owned()
}

/// A file chip's room before its label: the border, the padding, the icon
/// and the gap.
fn chip_lead(chip_size: f32) -> f32 {
    1.0 + (0.5 + 1.17 + 0.33) * chip_size
}

/// A link icon's room: `ms-[0.25em]`, 14px, `me-[0.2em]`.
fn link_icon_width(size: f32) -> f32 {
    0.25 * size + 14.0 + 0.2 * size
}

/// A transparent non-breaking space `width` wide in `font` (a section's
/// letter spacing goes before its glyph, so this never opens a paragraph).
fn spacer(ui: &Ui, font: egui::FontId, width: f32, line_height: f32) -> egui::TextFormat {
    let nbsp = ui.fonts_mut(|f| f.glyph_width(&font, '\u{a0}'));
    let mut format = widgets::format(font, Color32::TRANSPARENT, line_height);
    format.extra_letter_spacing = width - nbsp;
    format
}

/// Appends one section per call: the inline's bookkeeping (`chips`,
/// `files`, `icons`, `links`) is indexed by section, so egui's merging of
/// a section into the previous one of the same format must not happen.
fn push_section(job: &mut LayoutJob, text: &str, leading_space: f32, format: egui::TextFormat) {
    let start = job.text.len();
    job.text.push_str(text);
    job.sections.push(egui::text::LayoutSection {
        leading_space,
        byte_range: egui::text::ByteIndex(start)..egui::text::ByteIndex(job.text.len()),
        format,
    });
}

/// What inline chips read from their message: the parent-folder suffixes of
/// file chips sharing a basename, and the hosts links' icons may load from
/// by themselves (`Markdown::sources`).
#[derive(Clone, Copy)]
struct Chips<'s> {
    suffixes: &'s HashMap<String, String>,
    sources: &'s HashSet<String>,
    strangers: bool,
    /// Whose formulas the text's are.
    owner: math::Owner,
}

/// An inline code chip's text between its pads. CSS: 12px mono, padding .1rem .35rem, 1px border.
fn code_sections<'c>(ui: &Ui, code: &'c str, line_height: f32) -> [(&'c str, egui::TextFormat); 3] {
    let code_font = theme::mono(12.0);
    let space = ui.fonts_mut(|f| f.glyph_width(&code_font, ' '));
    let mut pad = widgets::format(code_font.clone(), Color32::TRANSPARENT, line_height);
    pad.extra_letter_spacing = 6.6 - space;
    let code_format = widgets::format(code_font, theme::foreground(), line_height);
    [(" ", pad.clone()), (code, code_format), (" ", pad)]
}

/// The job and its per-section metadata, with a line break inserted before
/// the sections (by their index without the inserted breaks) in `breaks`, and
/// around the formulas that have a line of their own, unless all goes on `one_line`.
#[allow(clippy::too_many_arguments)]
fn build_inlines(
    ui: &Ui,
    inlines: &[Inline],
    size: f32,
    line_height: f32,
    base_weight: Weight,
    color: Color32,
    (wrap, one_line): (f32, bool),
    context: Chips<'_>,
    breaks: &std::collections::HashSet<usize>,
) -> (LayoutJob, Inlines, Vec<Option<usize>>) {
    let mut job = LayoutJob::default();
    let mut chips = Vec::new();
    let mut files = Vec::new();
    let mut icons = Vec::new();
    let mut links = Vec::new();
    // Where breaks were inserted (job section indices).
    let mut inserted: Vec<usize> = Vec::new();
    let newline = widgets::format(font(size, base_weight), Color32::TRANSPARENT, line_height);
    let break_before = |job: &mut LayoutJob,
                        chips: &mut Vec<Option<usize>>,
                        files: &mut Vec<Option<(usize, ChipRef)>>,
                        icons: &mut Vec<Option<md_links::LinkIcon>>,
                        links: &mut Vec<Option<String>>,
                        inserted: &mut Vec<usize>| {
        let original = chips.len() - inserted.len();
        if breaks.contains(&original) {
            inserted.push(chips.len());
            // The zero-width space marks the break as layout-only, so copies
            // drop it (`widgets::CopyCleanup`).
            push_section(job, "\u{200B}\n", 0.0, newline.clone());
            chips.push(None);
            files.push(None);
            icons.push(None);
            links.push(None);
        }
    };
    let mut chip = 0;
    let mut file_chip = 0;
    let mut previous_link: Option<String> = None;
    let mut owned: Vec<(Range<usize>, usize)> = Vec::new();
    let mut units: Vec<math::Unit> = Vec::new();
    let mut refused = Vec::new();
    let mut after_formula = false;
    let latex = inlines.iter().map(|inline| match inline {
        Inline::Math(formula, _) => formula.latex(),
        _ => 0,
    });
    let typesets = latex.sum::<usize>() <= math::MOST_LATEX;
    for (inline_index, inline) in inlines.iter().enumerate() {
        let look = match inline {
            Inline::Math(..) if !typesets => Some(math::Look::Text),
            Inline::Math(formula, style) => {
                let color = style.link.as_ref().map_or(color, |_| INFO_FOREGROUND);
                let text = (size, color);
                Some(math::look(
                    ui.ctx(),
                    context.owner,
                    formula,
                    text,
                    (wrap, one_line),
                ))
            }
            _ => None,
        };
        let alone = matches!(&look, Some(math::Look::Typeset(unit)) if unit.alone);
        if after_formula || alone && !chips.is_empty() {
            inserted.push(chips.len());
            // A copy keeps this one.
            push_section(&mut job, "\n", 0.0, newline.clone());
            chips.push(None);
            files.push(None);
            icons.push(None);
            links.push(None);
        }
        after_formula = alone;
        let first_section = chips.len();
        // A link leads with its site's icon (`ms-[0.25em] me-[0.2em]`
        // around 14px), kept on the line of its first word.
        // The room goes before the link's first text (`leading_space`).
        let link = match inline {
            Inline::Text(_, style) | Inline::Math(_, style) => style.link.clone(),
            _ => None,
        };
        let mut link_icon = None;
        if let Some(url) = &link
            && previous_link.as_ref() != Some(url)
            && let Some(host) = md_links::external_host(url)
        {
            link_icon = Some(md_links::link_icon(&host, context.sources, ui.ctx()));
        }
        previous_link = link;
        match inline {
            Inline::Text(text, style) => {
                let weight = if style.superscript {
                    Weight::SemiBold
                } else if style.bold {
                    Weight::Bold
                } else {
                    base_weight
                };
                let text_size = if style.superscript { 11.0 } else { size };
                let mut format = widgets::format(font(text_size, weight), color, line_height);
                if style.superscript {
                    format.valign = egui::Align::TOP;
                }
                format.italics = style.italic;
                if style.strike {
                    format.strikethrough = Stroke::new(1.0, color);
                }
                if style.link.is_some() {
                    format.color = INFO_FOREGROUND;
                }
                if style.named {
                    format.color = theme::warning_foreground();
                    format.background = theme::alpha(theme::warning(), 0.16);
                }
                let leading = if link_icon.is_some() {
                    break_before(
                        &mut job,
                        &mut chips,
                        &mut files,
                        &mut icons,
                        &mut links,
                        &mut inserted,
                    );
                    link_icon_width(size)
                } else {
                    0.0
                };
                push_section(&mut job, text, leading, format);
                chips.push(None);
                files.push(None);
                icons.push(link_icon.take());
                links.push(style.link.clone());
            }
            Inline::File(file) => {
                // `ContextChip`: 0.86em medium text, 1px border, 0.5em
                // padding, a 1.17em icon and a 0.33em gap; it never wraps.
                let chip_size = size * 0.86;
                let chip_font = font(chip_size, Weight::Medium);
                let label = md_links::chip_label(file, context.suffixes).replace(' ', "\u{a0}");
                let [_, _, text] = md_links::mention_colors(theme::border(), theme::foreground());
                break_before(
                    &mut job,
                    &mut chips,
                    &mut files,
                    &mut icons,
                    &mut links,
                    &mut inserted,
                );
                push_section(
                    &mut job,
                    &label,
                    chip_lead(chip_size),
                    widgets::format(chip_font.clone(), text, line_height),
                );
                push_section(
                    &mut job,
                    "\u{a0}",
                    0.0,
                    spacer(ui, chip_font, 0.5 * chip_size + 1.0, line_height),
                );
                for _ in 0..2 {
                    chips.push(None);
                    files.push(Some((file_chip, ChipRef::File(file.clone()))));
                    icons.push(None);
                    links.push(None);
                }
                file_chip += 1;
            }
            Inline::Citation(citation) => {
                // `AssistantCitationChip`: the quote icon and the label
                // truncated at 16em, laid out like a file chip.
                let chip_size = size * 0.86;
                let chip_font = font(chip_size, Weight::Medium);
                let label = truncate_label(ui, &citation.label(), &chip_font, 16.0 * chip_size)
                    .replace(' ', "\u{a0}");
                // Inside chat text the source link takes the link color.
                let text = INFO_FOREGROUND;
                break_before(
                    &mut job,
                    &mut chips,
                    &mut files,
                    &mut icons,
                    &mut links,
                    &mut inserted,
                );
                push_section(
                    &mut job,
                    &label,
                    chip_lead(chip_size),
                    widgets::format(chip_font.clone(), text, line_height),
                );
                push_section(
                    &mut job,
                    "\u{a0}",
                    0.0,
                    spacer(ui, chip_font, 0.5 * chip_size + 1.0, line_height),
                );
                for _ in 0..2 {
                    chips.push(None);
                    files.push(Some((file_chip, ChipRef::Citation(citation.clone()))));
                    icons.push(None);
                    links.push(None);
                }
                file_chip += 1;
            }
            Inline::Context { kind, label, id } => {
                // `ContextChip` of the kind: its icon and label, laid out
                // like a file chip.
                let chip_size = size * 0.86;
                let chip_font = font(chip_size, Weight::Medium);
                let label_text = label.replace(' ', "\u{a0}");
                let (chroma, hue) = crate::ui::composer_context::kind_accent(kind);
                let [_, _, text] =
                    md_links::chip_colors(chroma, hue, theme::border(), theme::foreground());
                break_before(
                    &mut job,
                    &mut chips,
                    &mut files,
                    &mut icons,
                    &mut links,
                    &mut inserted,
                );
                push_section(
                    &mut job,
                    &label_text,
                    chip_lead(chip_size),
                    widgets::format(chip_font.clone(), text, line_height),
                );
                push_section(
                    &mut job,
                    "\u{a0}",
                    0.0,
                    spacer(ui, chip_font, 0.5 * chip_size + 1.0, line_height),
                );
                let chip_ref = ChipRef::Context {
                    kind: kind.clone(),
                    label: label.clone(),
                    id: id.clone(),
                };
                for _ in 0..2 {
                    chips.push(None);
                    files.push(Some((file_chip, chip_ref.clone())));
                    icons.push(None);
                    links.push(None);
                }
                file_chip += 1;
            }
            Inline::Math(formula, style) => {
                let mut format = widgets::format(font(size, base_weight), color, line_height);
                if style.link.is_some() {
                    format.color = INFO_FOREGROUND;
                }
                match look {
                    Some(math::Look::Typeset(mut unit)) => {
                        for (text, format) in unit.sections(job.text.len(), format) {
                            push_section(&mut job, &text, 0.0, format);
                            chips.push(None);
                        }
                        units.push(unit);
                    }
                    Some(math::Look::Refused(reason)) => {
                        for (text, format) in code_sections(ui, &formula.tex, line_height) {
                            refused.push((chips.len(), reason.clone()));
                            push_section(&mut job, text, 0.0, format);
                            chips.push(Some(chip));
                        }
                        chip += 1;
                    }
                    _ => {
                        push_section(&mut job, &formula.line(), 0.0, format);
                        chips.push(None);
                    }
                }
                files.resize(chips.len(), None);
                icons.resize_with(chips.len(), || None);
                links.resize(chips.len(), style.link.clone());
            }
            Inline::Code(code) => {
                for (text, format) in code_sections(ui, code, line_height) {
                    push_section(&mut job, text, 0.0, format);
                }
                chips.extend([Some(chip), Some(chip), Some(chip)]);
                files.extend([None, None, None]);
                icons.extend([None, None, None]);
                links.extend([None, None, None]);
                chip += 1;
            }
            Inline::Break => {
                push_section(
                    &mut job,
                    "\n",
                    0.0,
                    widgets::format(font(size, base_weight), color, line_height),
                );
                chips.push(None);
                files.push(None);
                icons.push(None);
                links.push(None);
            }
            // Never among words: `strangers` sets it apart.
            Inline::Image(_) => {}
        }
        owned.push((first_section..chips.len(), inline_index));
    }
    // Section owners, without the inserted breaks.
    let mut owners = vec![None; chips.len()];
    for (sections, inline_index) in owned {
        for section in sections {
            if inserted.binary_search(&section).is_err() {
                owners[section] = Some(inline_index);
            }
        }
    }
    // Each section's index without the inserted breaks.
    let mut original = 0;
    let origins: Vec<Option<usize>> = (0..chips.len())
        .map(|index| {
            if inserted.binary_search(&index).is_ok() {
                None
            } else {
                original += 1;
                Some(original - 1)
            }
        })
        .collect();
    let empty = widgets::center_rows(ui.fonts_mut(|f| f.layout_job(LayoutJob::default())));
    (
        job,
        Inlines {
            galley: empty,
            chips,
            files,
            icons,
            links,
            size,
            owners,
            source: Vec::new(),
            units,
            places: Arc::default(),
            drop: 0.0,
            refused,
            strangers: context.strangers,
        },
        origins,
    )
}

/// Lays the inlines out. A section whose room sits before it (a link's icon,
/// a chip's padding) must not start a wrapped row, where epaint drops that
/// room: such a section gets a line break of its own, like upstream's
/// `whitespace-nowrap` keeps the icon with its word.
#[allow(clippy::too_many_arguments)]
fn layout_inlines(
    ui: &Ui,
    inlines: &[Inline],
    size: f32,
    line_height: f32,
    base_weight: Weight,
    color: Color32,
    wrap: f32,
    context: Chips<'_>,
) -> Inlines {
    let mut breaks = std::collections::HashSet::new();
    loop {
        let (mut job, mut laid, origins) = build_inlines(
            ui,
            inlines,
            size,
            line_height,
            base_weight,
            color,
            (wrap, false),
            context,
            &breaks,
        );
        job.wrap.max_width = wrap;
        laid.galley = widgets::center_rows(ui.fonts_mut(|f| f.layout_job(job)));
        laid.source = inlines.to_vec();
        let sections = char_sections(&laid.galley);
        let mut added = false;
        let mut char_index = 0usize;
        let rows = &laid.galley.rows;
        for (row_index, placed) in rows.iter().enumerate() {
            let continues = row_index > 0 && !rows[row_index - 1].ends_with_newline;
            if continues && !placed.row.glyphs.is_empty() {
                let section = sections.get(char_index).copied().unwrap_or(0);
                let starts_section =
                    char_index == 0 || sections.get(char_index - 1).copied() != Some(section);
                let leading = laid
                    .galley
                    .job
                    .sections
                    .get(section)
                    .map_or(0.0, |s| s.leading_space);
                if starts_section
                    && leading > 0.0
                    && let Some(Some(original)) = origins.get(section)
                {
                    added |= breaks.insert(*original);
                }
            }
            char_index += placed.row.glyphs.len() + usize::from(placed.ends_with_newline);
        }
        if !added {
            laid.settle(ui, line_height);
            return laid;
        }
    }
}

/// A cell's inlines on one line, cut with an ellipsis past `max_width`
/// (`text-overflow: ellipsis`).
fn layout_line(
    ui: &Ui,
    inlines: &[Inline],
    line_height: f32,
    weight: Weight,
    color: Color32,
    max_width: f32,
    context: Chips<'_>,
) -> Inlines {
    let (mut job, mut laid, _) = build_inlines(
        ui,
        inlines,
        12.0,
        line_height,
        weight,
        color,
        (max_width, true),
        context,
        &Default::default(),
    );
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    laid.galley = widgets::center_rows(ui.fonts_mut(|f| f.layout_job(job)));
    laid.source = inlines.to_vec();
    laid.settle(ui, line_height);
    laid
}

/// Section index of every character of the galley's text.
fn char_sections(galley: &Galley) -> Vec<usize> {
    let sections = &galley.job.sections;
    // They follow one another in the text's order.
    let mut section = 0;
    let at = |(byte, _)| {
        while sections
            .get(section)
            .is_some_and(|s| s.byte_range.end.0 <= byte)
        {
            section += 1;
        }
        section
    };
    galley.job.text.char_indices().map(at).collect()
}

/// What a text is among the answer's, for a selection of it.
struct Copied {
    kind: md_copy::Kind,
    prefixes: Vec<md_copy::Prefix>,
    /// Its id in the speech (`read_aloud`).
    piece: egui::Id,
}

/// What is marked in a text.
struct Marks<'m> {
    /// A cited quote and its strength.
    quote: Option<&'m (String, f32)>,
    find: Option<&'m mut FindMarks>,
    said: Option<&'m mut read_aloud::Said>,
    /// A press on it does something else than read from there.
    pressed: bool,
}

/// Registers how the galley copies as markdown (`md_copy`): each inline's
/// character range.
fn register_copy(ui: &Ui, id: egui::Id, inlines: &Inlines, copy: Copied) {
    let text = &inlines.galley.job.text;
    let mut segments: Vec<(Range<usize>, Inline)> = Vec::new();
    let mut last_owner = None;
    let mut end = 0;
    for (section, owner) in inlines.galley.job.sections.iter().zip(&inlines.owners) {
        let start = end;
        let bytes = section.byte_range.start.0..section.byte_range.end.0;
        end += text[bytes].chars().count();
        let Some(owner) = *owner else {
            continue;
        };
        match segments.last_mut() {
            Some((range, _)) if last_owner == Some(owner) => range.end = end,
            _ => {
                if let Some(inline) = inlines.source.get(owner) {
                    segments.push((start..end, inline.clone()));
                    last_owner = Some(owner);
                }
            }
        }
    }
    let recipe = md_copy::Recipe {
        kind: copy.kind,
        prefixes: copy.prefixes,
        piece: copy.piece,
        segments,
    };
    ui.ctx()
        .plugin::<widgets::CopyCleanup>()
        .lock()
        .recipes
        .insert(id, Arc::new(recipe));
}

/// Where the characters of `range` are drawn, for a galley at `pos`: one box on each row.
fn boxes(pos: Pos2, galley: &Galley, range: &Range<usize>) -> Vec<Rect> {
    let mut boxes = Vec::new();
    let mut char_index = 0usize;
    for placed in &galley.rows {
        if char_index >= range.end {
            break;
        }
        let mut span: Option<(f32, f32)> = None;
        for glyph in &placed.row.glyphs {
            if range.contains(&char_index) {
                let right = glyph.pos.x + glyph.advance_width;
                span = Some(span.map_or((glyph.pos.x, right), |(l, _)| (l, right)));
            }
            char_index += 1;
        }
        if placed.ends_with_newline {
            char_index += 1;
        }
        if let Some((left, right)) = span {
            let row = placed.rect().translate(pos.to_vec2());
            boxes.push(Rect::from_min_max(
                Pos2::new(pos.x + placed.pos.x + left, row.top()),
                Pos2::new(pos.x + placed.pos.x + right, row.bottom()),
            ));
        }
    }
    boxes
}

/// A cited quote marked in the galley (`::highlight(t3-assistant-citation)`:
/// the primary color at `alpha`); a quote spanning blocks is matched line
/// by line.
fn paint_quote_highlight(ui: &Ui, pos: Pos2, galley: &Galley, quote: &str, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let text = galley.text();
    let color = theme::primary().gamma_multiply(alpha);
    for piece in quote.split('\n').map(str::trim).filter(|p| !p.is_empty()) {
        let Some((start, end)) = citations::find_quote(text, piece, 0) else {
            continue;
        };
        let range = text[..start].chars().count()..text[..end].chars().count();
        for rect in boxes(pos, galley, &range) {
            ui.painter().rect_filled(rect, 0.0, color);
        }
    }
}

/// `foldThreadSearchCase`: lower case where it keeps one character, final
/// sigma as sigma.
pub(crate) fn fold_find_case(text: &str) -> Vec<char> {
    text.chars()
        .map(|c| {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some('ς'), None) => 'σ',
                (Some(single), None) => single,
                _ => c,
            }
        })
        .collect()
}

/// `findThreadSearchOccurrences`: where `query` (folded) occurs in `text`,
/// as char ranges, without overlaps.
pub(crate) fn find_occurrences(text: &str, query: &[char]) -> Vec<std::ops::Range<usize>> {
    let text = fold_find_case(text);
    let mut out = Vec::new();
    if query.is_empty() {
        return out;
    }
    let mut at = 0;
    while at + query.len() <= text.len() {
        if text[at..at + query.len()] == *query {
            out.push(at..at + query.len());
            at += query.len();
        } else {
            at += 1;
        }
    }
    out
}

/// Find in thread's marks on one timeline entry (`threadFindHighlights.ts`):
/// the query's occurrences in each drawn text block, counted in reading
/// order as the server counts them; `active` is the selected one.
#[derive(Clone, Debug, Default)]
pub(crate) struct FindMarks {
    query: Vec<char>,
    active: Option<usize>,
    /// Occurrences met so far in the entry.
    pub(crate) seen: usize,
    /// Where the active occurrence was drawn.
    pub(crate) active_rect: Option<Rect>,
}

/// Rects of one galley's occurrences and whether each is the active one.
pub(crate) type MarkRects = Vec<(Rect, bool)>;

impl FindMarks {
    pub(crate) fn new(query: &str, active: Option<usize>) -> Self {
        Self {
            query: fold_find_case(query.trim()),
            active,
            ..Default::default()
        }
    }

    /// Counts `text`'s occurrences without drawing them (text drawn apart
    /// from a galley, like a plan's title).
    pub(crate) fn skip(&mut self, text: &str) {
        self.seen += find_occurrences(text, &self.query).len();
    }

    /// Paints the backgrounds of the occurrences in `galley` at `pos`
    /// (`::highlight(t3-thread-find)`, the active one
    /// `t3-thread-find-active`); `recolor` then repaints their text.
    pub(crate) fn mark(&mut self, ui: &Ui, pos: Pos2, galley: &Galley) -> MarkRects {
        let mut marks = Vec::new();
        for range in find_occurrences(galley.text(), &self.query) {
            let active = self.active == Some(self.seen);
            self.seen += 1;
            for rect in boxes(pos, galley, &range) {
                if active {
                    self.active_rect = Some(self.active_rect.map_or(rect, |r| r.union(rect)));
                }
                ui.painter().rect_filled(rect, 0.0, find_colors(active).0);
                marks.push((rect, active));
            }
        }
        marks
    }

    /// Repaints the marked text in the highlight's text color.
    pub(crate) fn recolor(ui: &Ui, pos: Pos2, galley: &Arc<Galley>, marks: &MarkRects) {
        for (rect, active) in marks {
            ui.painter()
                .with_clip_rect(rect.intersect(ui.clip_rect()))
                .galley_with_override_text_color(pos, galley.clone(), find_colors(*active).1);
        }
    }
}

/// The find highlight's background and text (`index.css`'s
/// `::highlight(t3-thread-find…)`).
fn find_colors(active: bool) -> (Color32, Color32) {
    let dark_text = Color32::from_rgb(33, 24, 10); // oklch(0.216164 0.028283 77.423)
    if active {
        (Color32::from_rgb(238, 165, 43), dark_text) // oklch(0.774202 0.151946 74.331)
    } else {
        (
            Color32::from_rgb(140, 108, 31),
            Color32::from_rgb(245, 245, 245),
        ) // oklch(0.55 0.1 85)
    }
}

/// Paints inline text, chip backgrounds and icons, and handles link clicks;
/// returns a file or citation chip that was clicked.
fn paint_inlines(
    ui: &mut Ui,
    pos: Pos2,
    inlines: &Inlines,
    id: egui::Id,
    copy: Copied,
    marks: Marks<'_>,
) -> Option<Opened> {
    let piece = copy.piece;
    register_copy(ui, id, inlines, copy);
    let painter = ui.painter().clone();
    if let Some((quote, alpha)) = marks.quote {
        paint_quote_highlight(ui, pos, &inlines.galley, quote, *alpha);
    }
    let (mut said, pressed) = (marks.said, marks.pressed);
    let marks = marks.find.map(|find| find.mark(ui, pos, &inlines.galley));
    let sections = char_sections(&inlines.galley);
    let chip_size = inlines.size * 0.86;
    let [chip_border, chip_fill, _] =
        md_links::mention_colors(theme::border(), theme::foreground());
    let [citation_border, citation_fill, _] = citations::chip_colors();
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut file_rects: Vec<(Rect, ChipRef)> = Vec::new();
    // Rows hold one glyph per character; a trailing `\n` is omitted.
    let mut char_index = 0usize;
    for placed in &inlines.galley.rows {
        let mut run: Option<(usize, f32, f32)> = None;
        let mut file_run: Option<(usize, f32, f32, ChipRef)> = None;
        let row_top = pos.y + placed.pos.y;
        let row_height = placed.row.size.y;
        let row_x = pos.x + placed.pos.x;
        let flush = |run: &mut Option<(usize, f32, f32)>| {
            if let Some((_, left, right)) = run.take() {
                let height = 21.0f32.min(row_height);
                let top = row_top + ((row_height - height) / 2.0).round();
                let rect = Rect::from_min_max(
                    Pos2::new(row_x + left, top),
                    Pos2::new(row_x + right, top + height),
                );
                painter.rect(
                    rect,
                    CornerRadius::same(6),
                    theme::muted(),
                    Stroke::new(1.0, theme::border()),
                    StrokeKind::Inside,
                );
            }
        };
        // A file chip: the fill, the border over it, the file-type icon.
        let mut flush_file = |file_run: &mut Option<(usize, f32, f32, ChipRef)>| {
            if let Some((_, left, right, chip)) = file_run.take() {
                let height = (1.41 * chip_size).round();
                let top = row_top + ((row_height - height) / 2.0).round();
                let rect = Rect::from_min_max(
                    Pos2::new((row_x + left).round(), top),
                    Pos2::new((row_x + right).round(), top + height),
                );
                let radius = CornerRadius::same((0.5 * chip_size).round() as u8);
                let (fill, border) = match &chip {
                    ChipRef::File(_) => (chip_fill, chip_border),
                    ChipRef::Citation(_) => (citation_fill, citation_border),
                    ChipRef::Context { kind, .. } => {
                        let (chroma, hue) = crate::ui::composer_context::kind_accent(kind);
                        let [border, fill, _] = md_links::chip_colors(
                            chroma,
                            hue,
                            theme::border(),
                            theme::foreground(),
                        );
                        (fill, border)
                    }
                };
                painter.rect_filled(rect, radius, fill);
                // A citation's source link tints on hover.
                if matches!(chip, ChipRef::Citation(_)) && pointer.is_some_and(|p| rect.contains(p))
                {
                    let hover = citations::chip_accent().gamma_multiply(0.17);
                    painter.rect_filled(rect.shrink(1.0), CornerRadius::same(4), hover);
                }
                painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
                let icon_size = (1.17 * chip_size).round();
                let icon = Rect::from_min_size(
                    Pos2::new(
                        rect.left() + 1.0 + (0.5 * chip_size).round(),
                        rect.center().y - icon_size / 2.0,
                    ),
                    Vec2::splat(icon_size),
                );
                let (name, tint) = match &chip {
                    ChipRef::File(file) if !md_links::basename(&file.path).contains('.') => {
                        ("folder", theme::muted_foreground())
                    }
                    ChipRef::File(file) => crate::ui::files::file_icon(&file.path),
                    ChipRef::Citation(_) => ("quote", INFO_FOREGROUND),
                    ChipRef::Context { kind, .. } => {
                        let (chroma, hue) = crate::ui::composer_context::kind_accent(kind);
                        let [_, _, text] = md_links::chip_colors(
                            chroma,
                            hue,
                            theme::border(),
                            theme::foreground(),
                        );
                        (crate::ui::composer_context::kind_icon(kind), text)
                    }
                };
                theme::paint_icon(ui, name, icon, icon_size, tint);
                file_rects.push((rect, chip));
            }
        };
        for glyph in &placed.row.glyphs {
            let section = sections.get(char_index).copied().unwrap_or(0);
            char_index += 1;
            let chip = inlines.chips.get(section).copied().flatten();
            match (chip, &mut run) {
                (Some(c), Some((current, _, right))) if *current == c => {
                    *right = glyph.pos.x + glyph.advance_width;
                }
                (Some(c), _) => {
                    flush(&mut run);
                    run = Some((c, glyph.pos.x, glyph.pos.x + glyph.advance_width));
                }
                (None, _) => flush(&mut run),
            }
            let file = inlines.files.get(section).cloned().flatten();
            match (file, &mut file_run) {
                (Some((c, _)), Some((current, _, right, _))) if *current == c => {
                    *right = glyph.pos.x + glyph.advance_width;
                }
                (Some((c, file)), _) => {
                    flush_file(&mut file_run);
                    // The run opens on the label; its room is to the left.
                    let left = glyph.pos.x - chip_lead(chip_size);
                    file_run = Some((c, left, glyph.pos.x + glyph.advance_width, file));
                }
                (None, _) => flush_file(&mut file_run),
            }
            // A link's icon sits in its first text's leading space.
            let first_of_section =
                char_index < 2 || sections.get(char_index - 2).copied() != Some(section);
            if first_of_section && let Some(Some(icon)) = inlines.icons.get(section) {
                let rect = Rect::from_min_size(
                    Pos2::new(
                        row_x + glyph.pos.x - link_icon_width(inlines.size) + 0.25 * inlines.size,
                        row_top + (row_height - 14.0) / 2.0 + 0.125 * inlines.size / 2.0,
                    ),
                    Vec2::splat(14.0),
                );
                match icon {
                    md_links::LinkIcon::Named(name) => {
                        theme::paint_icon(ui, name, rect, 14.0, INFO_FOREGROUND);
                    }
                    md_links::LinkIcon::Image(image) => {
                        crate::ui::attachments::paint_contain(
                            ui,
                            rect,
                            &format!("link-favicon:{:p}", Arc::as_ptr(image)),
                            image,
                            Color32::WHITE,
                        );
                    }
                }
            }
        }
        flush(&mut run);
        flush_file(&mut file_run);
        if placed.ends_with_newline {
            char_index += 1;
        }
    }
    // Over the chips, whose fill would hide it.
    if let Some(said) = &mut said {
        said.tint(ui, pos, inlines, piece);
    }
    let copies = has_formula(&inlines.source).then(|| {
        let copies = ui.ctx().plugin::<widgets::CopyCleanup>();
        let gathered = copies.lock().gathered();
        (copies, gathered)
    });
    let response =
        widgets::selectable_galley(ui, id, pos, inlines.galley.clone(), theme::foreground());
    if let Some((copies, gathered)) = copies {
        let mut copies = copies.lock();
        if copies.select_all {
            copies.gather_whole(gathered, inlines.written());
        }
    }
    math::paint(ui, pos, &inlines.units, &inlines.places, id);
    if let Some(marks) = &marks {
        FindMarks::recolor(ui, pos, &inlines.galley, marks);
    }
    // A right click on a link offers Copy Link in the text menu.
    if response.secondary_clicked()
        && let Some(at) = response.interact_pointer_pos()
    {
        let cursor = inlines.galley.cursor_from_pos(at - pos);
        let link = sections
            .get(cursor.index.0)
            .and_then(|s| inlines.links.get(*s).cloned().flatten())
            .filter(|url| url.starts_with("http://") || url.starts_with("https://"));
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(widgets::TEXT_MENU_REQUEST), (at, link)));
    }
    if inlines.strangers {
        return strangers::links(ui, pos, inlines, &sections, id).map(Opened::Link);
    }
    let mut opened = None;
    if let Some(pointer) = response.hover_pos() {
        if let Some((chip_rect, chip)) = file_rects.iter().find(|(r, _)| r.contains(pointer)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let chip_rect = *chip_rect;
            let tooltip = match chip {
                ChipRef::File(file) => match file.line {
                    Some(line) => format!("{}:{line}", file.path),
                    None => file.path.clone(),
                },
                ChipRef::Citation(_) => "View source".to_owned(),
                ChipRef::Context { label, .. } => label.clone(),
            };
            let clicked = response.clicked();
            response.on_hover_text(tooltip);
            if clicked {
                opened = Some(Opened::Chip(chip.clone()));
                // Where it sits, for a popover anchored on it.
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::new(CLICKED_CHIP), chip_rect));
            }
            return opened;
        }
        let cursor = inlines.galley.cursor_from_pos(pointer - pos);
        let section = sections.get(cursor.index.0).copied();
        let refused = inlines.refused.iter().find(|(s, _)| Some(*s) == section);
        if let Some((_, reason)) = refused {
            response.clone().on_hover_text(&**reason);
        }
        let link = section.and_then(|s| inlines.links.get(s).cloned().flatten());
        if link.is_none()
            && !pressed
            && let Some(said) = said
        {
            said.point(ui, &response, pos, inlines, (piece, cursor.index.0));
        }
        if let Some(url) = link {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if response.clicked() {
                // `handleMarkdownFragmentClick`: a plain click on `#…`
                // scrolls to its target; the message resolves it.
                if let Some(task) = url.strip_prefix(TASK_LINK) {
                    if let Ok(task) = task.parse::<usize>() {
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(egui::Id::new(TASK_CLICKED), task));
                    }
                } else if url.starts_with('#') {
                    if !ui.input(|i| i.modifiers.any()) {
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(egui::Id::new(FRAGMENT), url));
                    }
                } else {
                    widgets::open_external(&url);
                }
            }
        }
    }
    opened
}

/// `.chat-markdown td { max-width: 24rem }`.
const CELL_MAX: f32 = 384.0;

/// The temp-data key of the last clicked chip's rect.
pub(crate) const CLICKED_CHIP: &str = "markdown-clicked-chip";

/// `renderSkillInlineMarkdownChildren`: known `$skills` in text (not in
/// code or links) become skill chips.
fn skill_chip_blocks(blocks: &mut [Block]) {
    fn inlines(list: &mut Vec<Inline>) {
        let mut out = Vec::with_capacity(list.len());
        for inline in list.drain(..) {
            let Inline::Text(text, style) = &inline else {
                out.push(inline);
                continue;
            };
            if style.link.is_some() || !text.contains(crate::ui::command_menu::is_currency) {
                out.push(inline);
                continue;
            }
            // `SKILL_TOKEN_REGEX` here also matches at the text's end.
            let padded = format!("{text} ");
            let mut cursor = 0;
            for (name, range) in crate::ui::mentions::collect_skills(&padded) {
                let Some(meta) = crate::ui::cite::known_skill(&name) else {
                    continue;
                };
                if range.start > cursor {
                    out.push(Inline::Text(
                        text[cursor..range.start].to_owned(),
                        style.clone(),
                    ));
                }
                out.push(Inline::Context {
                    kind: "skill".into(),
                    label: meta.label,
                    id: name,
                });
                cursor = range.end.min(text.len());
            }
            if cursor == 0 {
                out.push(inline);
            } else if cursor < text.len() {
                out.push(Inline::Text(text[cursor..].to_owned(), style.clone()));
            }
        }
        *list = out;
    }
    for block in blocks {
        match block {
            Block::Paragraph(list) | Block::Heading(_, list) => inlines(list),
            Block::List { items, .. } => items.iter_mut().for_each(|item| skill_chip_blocks(item)),
            Block::Quote(children)
            | Block::Alert(_, children)
            | Block::Group {
                blocks: children, ..
            } => skill_chip_blocks(children),
            Block::Footnotes(list) => skill_chip_blocks(std::slice::from_mut(list.as_mut())),
            Block::Details {
                summary, blocks, ..
            } => {
                inlines(summary);
                skill_chip_blocks(blocks);
            }
            Block::Table { head, rows, .. } => {
                head.iter_mut().for_each(inlines);
                rows.iter_mut().flatten().for_each(inlines);
            }
            Block::Code { .. } | Block::Rule | Block::Image(_) | Block::Anchor(_) => {}
        }
    }
}

/// Context chips take their display kind (a pull request by its state).
fn context_display_kinds(blocks: &mut [Block], records: &[serde_json::Value]) {
    fn inlines(list: &mut [Inline], records: &[serde_json::Value]) {
        for inline in list {
            if let Inline::Context { kind, id, .. } = inline {
                let record = records.iter().find(|r| r["contextId"] == id.as_str());
                *kind = crate::ui::composer_context::display_kind(kind, record);
            }
        }
    }
    for block in blocks {
        match block {
            Block::Paragraph(list) | Block::Heading(_, list) => inlines(list, records),
            Block::List { items, .. } => items
                .iter_mut()
                .for_each(|item| context_display_kinds(item, records)),
            Block::Quote(children)
            | Block::Alert(_, children)
            | Block::Group {
                blocks: children, ..
            } => context_display_kinds(children, records),
            Block::Footnotes(list) => {
                context_display_kinds(std::slice::from_mut(list.as_mut()), records)
            }
            Block::Details {
                summary, blocks, ..
            } => {
                inlines(summary, records);
                context_display_kinds(blocks, records);
            }
            Block::Table { head, rows, .. } => {
                head.iter_mut().for_each(|cell| inlines(cell, records));
                rows.iter_mut()
                    .flatten()
                    .for_each(|cell| inlines(cell, records));
            }
            Block::Code { .. } | Block::Rule | Block::Image(_) | Block::Anchor(_) => {}
        }
    }
}

pub struct Markdown<'a> {
    pub highlighter: &'a mut Highlighter,
    pub id: egui::Id,
    /// A file chip clicked during `show`.
    pub(crate) opened_file: Option<FileRef>,
    /// A citation chip clicked during `show`.
    pub(crate) opened_citation: Option<Citation>,
    /// A cited quote to mark and its strength.
    pub(crate) highlight: Option<(String, f32)>,
    /// Find in thread's marks on this entry.
    pub(crate) find: Option<FindMarks>,
    /// What is being read aloud of this answer.
    pub(crate) said: Option<read_aloud::Said>,
    /// The lists and quotes around the block being drawn (copies).
    prefixes: Vec<md_copy::Prefix>,
    /// Parent-folder suffixes of file chips sharing a basename.
    suffixes: Arc<HashMap<String, String>>,
    /// Inside a quote, text takes the muted color.
    quoted: bool,
    /// The workspace and thread images resolve against.
    pub(crate) media_root: Option<String>,
    pub(crate) media_thread: Option<String>,
    /// The folder relative images resolve against (`imageBaseDir`; the
    /// workspace when unset).
    pub(crate) image_base: Option<String>,
    /// Where each block drawn starts, in the window.
    pub(crate) tops: Vec<BlockTop>,
    /// Signed URLs to ask for: (cache key, `assets.createUrl` payload).
    pub(crate) asset_requests: Vec<(String, serde_json::Value)>,
    /// The hosts of the answer's sources: its remote images and links'
    /// icons from them load by themselves, the rest on a click (ADR-0022).
    /// Empty outside an answer.
    pub(crate) sources: Arc<HashSet<String>>,
    /// An image clicked (expanded preview) or right-clicked (its menu).
    pub(crate) opened_media: Option<(crate::ui::media::Source, Arc<image::RgbaImage>)>,
    pub(crate) media_menu: Option<(crate::ui::media::Source, Pos2)>,
    /// User messages: line breaks kept, the text in this color, known
    /// `$skills` as chips.
    /// A context chip clicked during `show` (its context id).
    pub(crate) opened_context: Option<String>,
    /// The message's context records, for its chips' display kinds.
    pub(crate) context_records: Vec<serde_json::Value>,
    pub(crate) line_breaks: bool,
    pub(crate) text_color: Option<Color32>,
    pub(crate) skill_chips: bool,
    /// Task markers can be ticked (`TASK_CLICKED`).
    pub(crate) task_links: bool,
    /// Code blocks start wrapped (the `wordWrap` setting).
    pub(crate) word_wrap: bool,
    /// Formulas are typeset (the `mathRenderingEnabled` setting).
    pub(crate) math: bool,
    /// An answer in a project: a shell command can run in its terminal,
    /// and the one clicked lands here.
    pub(crate) can_run_shell: bool,
    pub(crate) streaming: bool,
    pub(crate) run_command: Option<String>,
    /// How far right the drawn content reached from the column's left, for a
    /// bubble that fits its text.
    pub(crate) used_width: f32,
    origin_x: f32,
    /// How much lower a formula puts the first line of the list's item being drawn: its marker
    /// goes with it.
    drop: Option<f32>,
    /// Inside the footnotes: 12px text.
    small: bool,
    /// The text is of people the owner did not choose: it shows, and does nothing by itself.
    pub(crate) strangers: Option<Strangers>,
}

impl<'a> Markdown<'a> {
    pub fn new(highlighter: &'a mut Highlighter, id: egui::Id) -> Self {
        Self {
            highlighter,
            id,
            opened_file: None,
            opened_citation: None,
            highlight: None,
            find: None,
            said: None,
            prefixes: Vec::new(),
            suffixes: Arc::default(),
            quoted: false,
            media_root: None,
            media_thread: None,
            image_base: None,
            tops: Vec::new(),
            asset_requests: Vec::new(),
            sources: Arc::default(),
            opened_media: None,
            media_menu: None,
            opened_context: None,
            context_records: Vec::new(),
            line_breaks: false,
            text_color: None,
            skill_chips: false,
            task_links: false,
            word_wrap: true,
            math: false,
            can_run_shell: false,
            streaming: false,
            run_command: None,
            used_width: 0.0,
            origin_x: 0.0,
            drop: None,
            small: false,
            strangers: None,
        }
    }

    fn chips(&self) -> Chips<'_> {
        Chips {
            suffixes: &self.suffixes,
            sources: &self.sources,
            strangers: self.strangers.is_some(),
            owner: math::Owner::thread(self.media_thread.as_deref()),
        }
    }

    /// Body text size and line height: 12px in the footnotes.
    fn body(&self) -> (f32, f32) {
        if self.small {
            (12.0, 19.5)
        } else {
            (BODY, BODY_LINE)
        }
    }

    fn copied(&self, kind: md_copy::Kind, piece: egui::Id) -> Copied {
        Copied {
            kind,
            prefixes: self.prefixes.clone(),
            piece,
        }
    }

    fn marks(&mut self) -> Marks<'_> {
        Marks {
            quote: self.highlight.as_ref(),
            find: self.find.as_mut(),
            said: self.said.as_mut(),
            pressed: false,
        }
    }

    fn note_width(&mut self, right: f32) {
        self.used_width = self.used_width.max(right - self.origin_x);
    }

    fn open(&mut self, opened: Opened) {
        match opened {
            Opened::Chip(ChipRef::File(file)) => self.opened_file = Some(file),
            Opened::Chip(ChipRef::Citation(citation)) => self.opened_citation = Some(citation),
            Opened::Chip(ChipRef::Context { id, .. }) => self.opened_context = Some(id),
            Opened::Link(link) => {
                if let Some(strangers) = &mut self.strangers {
                    strangers.opened_link = Some(link);
                }
            }
        }
    }

    /// Renders `text` into the column starting at `ui.cursor()`; returns its height.
    pub fn show(&mut self, ui: &mut Ui, text: &str, width: f32) -> f32 {
        let (blocks, suffixes) = self.parsed(ui.ctx(), text);
        self.suffixes = suffixes;
        self.show_blocks(ui, &blocks, width)
    }

    fn show_blocks(&mut self, ui: &mut Ui, blocks: &[Block], width: f32) -> f32 {
        self.origin_x = ui.cursor().left();
        self.used_width = 0.0;
        let top = ui.cursor().top();
        self.blocks(ui, blocks, width, 0, self.id);
        let clicked = ui
            .ctx()
            .data(|d| d.get_temp::<String>(egui::Id::new(FRAGMENT)));
        if let Some(href) = clicked {
            ui.ctx()
                .data_mut(|d| d.remove::<String>(egui::Id::new(FRAGMENT)));
            match fragment_target(ui.ctx(), self.id, &href) {
                Some(target) => ui.scroll_to_rect(target, Some(egui::Align::Min)),
                // Out of view, it is not drawn: once more, with what holds it.
                None if self.strangers.as_ref().is_some_and(|s| !s.seeking()) => {
                    strangers::seek(ui.ctx(), self.id, href)
                }
                None => {}
            }
        }
        ui.cursor().top() - top
    }

    /// `text`'s blocks and chip suffixes, parsed once while it stays on
    /// screen: a frame that redraws a thread parses only what changed.
    fn parsed(&self, ctx: &egui::Context, text: &str) -> Parsed {
        use std::hash::{Hash, Hasher};
        thread_local! {
            static PARSED: std::cell::RefCell<HashMap<u64, (Parsed, u64)>> =
                Default::default();
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (text, self.line_breaks, self.skill_chips, self.task_links).hash(&mut hasher);
        self.math.then_some(self.streaming).hash(&mut hasher);
        for record in &self.context_records {
            record.to_string().hash(&mut hasher);
        }
        let key = hasher.finish();
        let frame = ctx.cumulative_frame_nr();
        if let Some(parsed) = PARSED.with_borrow_mut(|cache| {
            cache.get_mut(&key).map(|(parsed, used)| {
                *used = frame;
                parsed.clone()
            })
        }) {
            return parsed;
        }
        TASK_LINKS.set(self.task_links);
        let formulas = self
            .math
            .then(|| math::events(text, MARKDOWN, self.streaming));
        let mut blocks = match formulas.flatten() {
            Some(events) => parse_events(events, self.line_breaks),
            None => parse_with(text, self.line_breaks),
        };
        TASK_LINKS.set(false);
        if self.skill_chips {
            skill_chip_blocks(&mut blocks);
        }
        if !self.context_records.is_empty() {
            context_display_kinds(&mut blocks, &self.context_records);
        }
        let mut files = Vec::new();
        collect_files(&blocks, &mut files);
        let parsed = (
            Arc::new(blocks),
            Arc::new(md_links::parent_suffixes(&files)),
        );
        PARSED.with_borrow_mut(|cache| {
            // Past this many, what the last frames did not draw goes.
            if cache.len() >= 512 {
                cache.retain(|_, (_, used)| *used + 1 >= frame);
            }
            cache.insert(key, (parsed.clone(), frame));
        });
        parsed
    }

    /// Block ids nest under `parent` so list items and quotes never collide.
    fn blocks(
        &mut self,
        ui: &mut Ui,
        blocks: &[Block],
        width: f32,
        depth: usize,
        parent: egui::Id,
    ) {
        self.column(ui, blocks, None, width, depth, parent);
    }

    /// `blocks` with `gap` between them, or their own margins.
    fn column(
        &mut self,
        ui: &mut Ui,
        blocks: &[Block],
        gap: Option<f32>,
        width: f32,
        depth: usize,
        parent: egui::Id,
    ) {
        let mut previous_bottom: Option<f32> = None;
        let mut anchors: Vec<&str> = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            if let Block::Anchor(anchor) = block {
                anchors.push(anchor);
                continue;
            }
            let (top, bottom) = margins(block);
            if let Some(previous) = previous_bottom {
                ui.add_space(gap.unwrap_or(previous.max(top)));
            }
            for anchor in anchors.drain(..) {
                let at = Rect::from_min_size(ui.cursor().min, Vec2::new(width, 1.0));
                register_anchor(ui.ctx(), self.id, anchor, at);
            }
            let id = parent.with(index);
            self.tops.push(BlockTop {
                id,
                top: ui.cursor().top(),
                picture: match block {
                    Block::Image(_) => true,
                    Block::Code { language, .. } => language.eq_ignore_ascii_case("mermaid"),
                    // A formula is as tall as its LaTeX until it is typeset.
                    Block::Paragraph(words) | Block::Heading(_, words) => has_formula(words),
                    Block::Table { head, rows, .. } => {
                        let mut cells = std::iter::once(head).chain(rows).flatten();
                        cells.any(|cell| has_formula(cell))
                    }
                    _ => false,
                },
            });
            // Code, tables, images and rules take the column's width.
            if matches!(
                block,
                Block::Code { .. } | Block::Table { .. } | Block::Image(_) | Block::Rule
            ) {
                self.note_width(ui.cursor().left() + width);
            }
            match &self.strangers {
                Some(strangers) if !strangers.seeks(block) => {
                    let images = strangers.images();
                    in_view::cell(
                        ui,
                        id,
                        || strangers::guess(block, width, images.as_deref()),
                        |ui| self.block(ui, block, width, depth, id),
                    );
                }
                _ => self.block(ui, block, width, depth, id),
            }
            previous_bottom = Some(bottom);
        }
    }

    fn block(&mut self, ui: &mut Ui, block: &Block, width: f32, depth: usize, id: egui::Id) {
        // `.chat-markdown blockquote`: `color: var(--contrast-muted-foreground)`.
        let paragraph_color = if self.quoted {
            theme::muted_foreground()
        } else {
            self.text_color
                .unwrap_or(theme::alpha(theme::foreground(), 0.8))
        };
        match block {
            Block::Paragraph(inlines) => {
                let (body, body_line) = self.body();
                let laid = layout_inlines(
                    ui,
                    inlines,
                    body,
                    body_line,
                    Weight::Regular,
                    paragraph_color,
                    width,
                    self.chips(),
                );
                self.drop.get_or_insert(laid.drop);
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(width, laid.galley.size().y), Sense::hover());
                self.note_width(rect.left() + laid.galley.size().x);
                if let Some(opened) = paint_inlines(
                    ui,
                    rect.min,
                    &laid,
                    id,
                    self.copied(md_copy::Kind::Paragraph, id),
                    self.marks(),
                ) {
                    self.open(opened);
                }
            }
            Block::Heading(level, inlines) => {
                let size = match level {
                    1 => 20.0,
                    2 => 18.0,
                    3 => 16.0,
                    _ => 14.0,
                };
                let color = if *level == 6 {
                    theme::muted_foreground()
                } else {
                    theme::foreground()
                };
                let laid = layout_inlines(
                    ui,
                    inlines,
                    size,
                    (size * 1.3).round_ui(),
                    Weight::SemiBold,
                    color,
                    width,
                    self.chips(),
                );
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(width, laid.galley.size().y), Sense::hover());
                self.note_width(rect.left() + laid.galley.size().x);
                if let Some(opened) = paint_inlines(
                    ui,
                    rect.min,
                    &laid,
                    id,
                    self.copied(md_copy::Kind::Heading(*level), id),
                    self.marks(),
                ) {
                    self.open(opened);
                }
            }
            Block::List { start, items } => {
                for (number, item) in items.iter().enumerate() {
                    if number > 0 {
                        // li + li; `.footnotes li + li` is roomier.
                        ui.add_space(if self.small { 5.6 } else { 4.0 });
                    }
                    let top = ui.cursor().top();
                    let left = ui.cursor().left();
                    self.prefixes.push(md_copy::Prefix::Item {
                        id: id.with(number),
                        list: id,
                        marker: match start {
                            Some(first) => format!("{}. ", first + number as u64),
                            None => "- ".to_owned(),
                        },
                    });
                    let around = self.drop.take();
                    ui.scope_builder(
                        egui::UiBuilder::new().max_rect(Rect::from_min_size(
                            Pos2::new(left + 20.0, top),
                            Vec2::new(width - 20.0, f32::INFINITY),
                        )),
                        |ui| self.blocks(ui, item, width - 20.0, depth + 1, id.with(number)),
                    );
                    self.prefixes.pop();
                    let drop = std::mem::replace(&mut self.drop, around);
                    let top = match item.first() {
                        Some(Block::Paragraph(_)) => top + drop.unwrap_or_default(),
                        _ => top,
                    };
                    let (body, body_line) = self.body();
                    let marker_center = Pos2::new(left + 6.5, top + body_line / 2.0);
                    match start {
                        Some(first) => {
                            let label = format!("{}.", first + number as u64);
                            let galley = widgets::galley(
                                ui,
                                &label,
                                font(body, Weight::Regular),
                                paragraph_color,
                                body_line,
                                f32::INFINITY,
                            );
                            let x = left + 20.0 - 6.0 - galley.size().x;
                            ui.painter()
                                .galley(Pos2::new(x, top), galley, paragraph_color);
                        }
                        None => match depth {
                            0 => {
                                ui.painter()
                                    .circle_filled(marker_center, 2.6, paragraph_color);
                            }
                            1 => {
                                ui.painter().circle_stroke(
                                    marker_center,
                                    2.3,
                                    Stroke::new(1.0, paragraph_color),
                                );
                            }
                            _ => {
                                ui.painter().rect_filled(
                                    Rect::from_center_size(marker_center, Vec2::splat(4.5)),
                                    0.0,
                                    paragraph_color,
                                );
                            }
                        },
                    }
                }
            }
            Block::Code {
                language,
                code,
                meta,
                part,
            } => {
                let fence = Fence {
                    language,
                    code,
                    meta,
                    part: part.as_ref(),
                };
                self.code_block(ui, fence, width, id);
            }
            Block::Table {
                alignments,
                head,
                rows,
            } => self.table(ui, alignments, head, rows, width, id),
            Block::Quote(blocks) => {
                let top = ui.cursor().top();
                let left = ui.cursor().left();
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(Rect::from_min_size(
                        Pos2::new(left + 14.8, top),
                        Vec2::new(width - 14.8, f32::INFINITY),
                    )),
                    |ui| {
                        let quoted = std::mem::replace(&mut self.quoted, true);
                        self.prefixes.push(md_copy::Prefix::Quote);
                        self.blocks(ui, blocks, width - 14.8, depth + 1, id.with("quote"));
                        self.prefixes.pop();
                        self.quoted = quoted;
                    },
                );
                let bottom = ui.cursor().top();
                ui.painter().rect_filled(
                    Rect::from_min_max(Pos2::new(left, top), Pos2::new(left + 2.0, bottom)),
                    0.0,
                    theme::border(),
                );
            }
            Block::Alert(kind, blocks) => self.alert(ui, kind, blocks, width, depth, id),
            Block::Details {
                summary,
                open,
                blocks,
            } => self.details(ui, summary, *open, blocks, width, depth, id),
            // Registered by `blocks` at the next block's top.
            Block::Anchor(_) => {}
            Block::Footnotes(list) => {
                let (rule, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
                ui.painter().rect_filled(rule, 0.0, theme::border());
                ui.add_space(12.0);
                let (small, quoted) = (self.small, self.quoted);
                self.small = true;
                self.quoted = true;
                self.block(ui, list, width, depth, id.with("footnotes"));
                self.small = small;
                self.quoted = quoted;
            }
            Block::Rule => {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
                ui.painter().rect_filled(rect, 0.0, theme::border());
            }
            Block::Image(picture) => self.image_block(ui, picture, width, id),
            Block::Group { blocks, gap } => self.column(ui, blocks, *gap, width, depth, id),
        }
    }

    /// A GitHub alert (`MarkdownBlockquote` with `data-alert`): a colored
    /// left border, the kind's icon and title, then its text, not muted.
    fn alert(
        &mut self,
        ui: &mut Ui,
        kind: &str,
        blocks: &[Block],
        width: f32,
        depth: usize,
        id: egui::Id,
    ) {
        // Tailwind's 500 borders at 70%, the titles' 400.
        let (label, icon, border, title) = match kind {
            "tip" => ("Tip", "lightbulb", 0x10b981, 0x34d399),
            "important" => ("Important", "message-square-warning", 0xa855f7, 0xc084fc),
            "warning" => ("Warning", "triangle-alert", 0xf59e0b, 0xf59e0b),
            "caution" => ("Caution", "octagon-alert", 0xef4444, 0xf87171),
            _ => ("Note", "info", 0x3b82f6, 0x60a5fa),
        };
        let rgb = |hex: u32| Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
        let top = ui.cursor().top();
        let left = ui.cursor().left();
        let inner = width - 14.0;
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(Rect::from_min_size(
                Pos2::new(left + 14.0, top),
                Vec2::new(inner, f32::INFINITY),
            )),
            |ui| {
                let (row, _) = ui.allocate_exact_size(Vec2::new(inner, BODY_LINE), Sense::hover());
                theme::paint_icon(
                    ui,
                    icon,
                    Rect::from_min_size(
                        Pos2::new(row.left(), row.center().y - 7.0),
                        Vec2::splat(14.0),
                    ),
                    14.0,
                    rgb(title),
                );
                widgets::text(
                    ui,
                    Pos2::new(row.left() + 14.0 + 6.0, row.top()),
                    label,
                    font(BODY, Weight::Medium),
                    rgb(title),
                    BODY_LINE,
                );
                ui.add_space(4.0);
                let quoted = std::mem::replace(&mut self.quoted, false);
                self.blocks(ui, blocks, inner, depth + 1, id.with("alert"));
                self.quoted = quoted;
            },
        );
        let bottom = ui.cursor().top();
        ui.painter().rect_filled(
            Rect::from_min_max(Pos2::new(left, top), Pos2::new(left + 2.0, bottom)),
            0.0,
            theme::alpha(rgb(border), 0.7),
        );
    }

    /// `MarkdownDetails`: a full-width row between hairlines, its chevron
    /// turning as the summary opens the indented content.
    #[allow(clippy::too_many_arguments)]
    fn details(
        &mut self,
        ui: &mut Ui,
        summary: &[Inline],
        open: bool,
        blocks: &[Block],
        width: f32,
        depth: usize,
        id: egui::Id,
    ) {
        let state = id.with("details-open");
        let expanded = ui.data(|d| d.get_temp::<bool>(state)).unwrap_or(open);
        let left = ui.cursor().left();
        let top = ui.cursor().top();
        let laid = layout_inlines(
            ui,
            summary,
            BODY,
            20.0,
            Weight::Medium,
            theme::foreground(),
            width - 24.0,
            self.chips(),
        );
        let height = laid.galley.size().y.max(20.0) + 16.0;
        let (row, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
        self.note_width(row.right());
        // The summary's selectable text takes the press: a click (no drag)
        // anywhere on the row still toggles it.
        let clicked = response.clicked()
            || (ui.rect_contains_pointer(row) && ui.input(|i| i.pointer.primary_clicked()));
        if clicked {
            ui.data_mut(|d| d.insert_temp(state, !expanded));
        }
        if ui.rect_contains_pointer(row) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let chevron = if expanded {
            "chevron-down"
        } else {
            "chevron-right"
        };
        theme::paint_icon(
            ui,
            chevron,
            Rect::from_min_size(Pos2::new(left, row.top() + 10.0), Vec2::splat(16.0)),
            16.0,
            theme::muted_foreground(),
        );
        if let Some(opened) = paint_inlines(
            ui,
            Pos2::new(left + 24.0, row.top() + 8.0),
            &laid,
            id.with("summary"),
            self.copied(md_copy::Kind::Paragraph, id.with("summary")),
            Marks {
                pressed: true,
                ..self.marks()
            },
        ) {
            self.open(opened);
        }
        if expanded {
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(Rect::from_min_size(
                    Pos2::new(left + 24.0, row.bottom()),
                    Vec2::new(width - 24.0, f32::INFINITY),
                )),
                |ui| self.blocks(ui, blocks, width - 24.0, depth + 1, id.with("details")),
            );
            ui.add_space(12.0);
        }
        let bottom = ui.cursor().top();
        let line = theme::alpha(theme::border(), 0.6);
        let painter = ui.painter();
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, 1.0)),
            0.0,
            line,
        );
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(left, bottom - 1.0), Vec2::new(width, 1.0)),
            0.0,
            line,
        );
    }

    /// `ChatMarkdownImage` / `ChatMarkdownAssetImage`: a host file through a
    /// signed asset URL, framed (`rounded-lg border border-border/40`), or a
    /// direct URL, bare; at its natural size within 30rem and the column. A
    /// 16:9 slot (or the size the server read) holds its place while it
    /// loads and says "Image unavailable" if it fails. A click expands it;
    /// a right click opens its menu.
    /// `ChatMarkdownVideo`: 30rem at most, framed, playing in place.
    fn video_block(&mut self, ui: &mut Ui, src: &str, alt: &str, width: f32, id: egui::Id) {
        use crate::ui::media::ImageSource;
        let key = match &self.image_source(src) {
            ImageSource::Direct(uri) => {
                let key = format!("md-video:{uri}");
                if !crate::ui::video::known(&key) {
                    // The player asks its host for it wherever it is: only the owner starts it.
                    if self.strangers.is_some()
                        && !self.click_chip(ui, "Load video", "play", (alt, uri), id)
                    {
                        return;
                    }
                    crate::ui::video::set_source(&key, Some(uri.clone()));
                }
                key
            }
            ImageSource::File(path) => {
                let thread = self.media_thread.clone().unwrap_or_default();
                let key = format!("md-video:{thread}:{path}");
                if !crate::ui::video::requested(&key) && !thread.is_empty() {
                    crate::ui::video::mark_requested(&key);
                    self.asset_requests.push((
                        key.clone(),
                        serde_json::json!({"resource": {
                            "_tag": "media-file", "threadId": thread, "path": path,
                        }}),
                    ));
                }
                key
            }
            ImageSource::Blocked => {
                self.image_unavailable_chip(ui, alt);
                return;
            }
        };
        let size = fitted(crate::ui::video::natural_size(&key), width);
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, size.y), Sense::hover());
        let rect = Rect::from_min_size(row.min, size);
        self.note_width(rect.right());
        crate::ui::video::player(ui, &key, rect, alt.trim(), false);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            egui::Stroke::new(1.0, theme::alpha(theme::border(), 0.4)),
            egui::StrokeKind::Inside,
        );
    }

    /// Where an image or a video of the text is. A stranger's is on the web or nowhere: never a
    /// file of the server's machine.
    fn image_source(&self, src: &str) -> crate::ui::media::ImageSource {
        match &self.strangers {
            Some(strangers) => strangers.image_source(src),
            None => crate::ui::media::classify(
                src,
                self.image_base.as_deref().or(self.media_root.as_deref()),
            ),
        }
    }

    fn image_block(&mut self, ui: &mut Ui, picture: &Picture, width: f32, id: egui::Id) {
        use crate::ui::attachments;
        use crate::ui::media::{self, ImageSource};
        let Picture { src, alt, link } = picture;
        // `mediaKindFromPath`: a video plays instead.
        if crate::ui::video::is_video_path(src) {
            self.video_block(ui, src, alt, width, id);
            return;
        }
        let classified = self.image_source(src);
        let (key, reference, framed) = match &classified {
            ImageSource::Direct(uri) => {
                (format!("md-direct:{uri}"), media::url_reference(uri), false)
            }
            ImageSource::File(path) => (
                format!(
                    "md-file:{}:{path}",
                    self.media_thread.as_deref().unwrap_or_default()
                ),
                Some(media::file_reference(path, self.media_root.as_deref())),
                true,
            ),
            ImageSource::Blocked => {
                let chip = self.image_unavailable_chip(ui, alt);
                if let (Some(address), true) = (link, self.strangers.is_some()) {
                    let response = ui.interact(chip, id.with("image"), Sense::click());
                    show_focus(ui, &response, chip, 8);
                    let label = unavailable_label(alt);
                    if let Some(address) = strangers::lead(ui, &response, &label, address) {
                        self.open(Opened::Link(address));
                    }
                }
                return;
            }
        };
        let loaded = attachments::media_state(&key);
        if loaded.is_none() || matches!(loaded, Some(MediaState::Refused)) {
            match &classified {
                ImageSource::Direct(uri) => {
                    let by_itself = match &self.strangers {
                        _ if loaded.is_some() => None,
                        Some(strangers) => strangers.fetch(uri),
                        None => attachments::loads_by_itself(uri, &self.sources)
                            .then(|| Some(attachments::Fetch::BySelf(self.sources.clone()))),
                    };
                    // Any other remote image waits for the owner's click, and so
                    // does one the rule refused while loading.
                    let Some(fetch) = by_itself else {
                        if self.click_chip(ui, "Load image", "image", (alt, uri), id) {
                            let clicked = attachments::Fetch::Clicked;
                            attachments::load_direct(&key, uri, clicked, ui.ctx());
                        }
                        return;
                    };
                    // Without one, too many are asked already: its turn comes.
                    if let Some(fetch) = fetch {
                        attachments::load_direct(&key, uri, fetch, ui.ctx());
                    }
                }
                ImageSource::File(path) => {
                    if let Some(thread) = &self.media_thread {
                        attachments::mark_loading(&key);
                        self.asset_requests.push((
                            key.clone(),
                            serde_json::json!({"resource": {
                                "_tag": "media-file", "threadId": thread, "path": path,
                            }}),
                        ));
                    }
                }
                ImageSource::Blocked => {}
            }
        }
        let state = attachments::media_state(&key);
        let natural = match &state {
            Some(MediaState::Ready(image)) => Some((image.width(), image.height())),
            _ => attachments::image_size(&key),
        };
        let size = fitted(natural, width);
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, size.y), Sense::hover());
        let rect = Rect::from_min_size(row.min, size);
        let radius = CornerRadius::same(8);
        let border = egui::Stroke::new(1.0, theme::alpha(theme::border(), 0.4));
        let source = media::Source {
            name: if alt.trim().is_empty() {
                "image".into()
            } else {
                alt.trim().to_owned()
            },
            reference,
            key: key.clone(),
            local_file: None,
        };
        // A stranger's that its forge did not give, such as an upload that asks for a sign-in: the
        // browser may have it. It is not asked again.
        let elsewhere = match (&state, &classified) {
            (Some(MediaState::Failed), ImageSource::Direct(uri)) if self.strangers.is_some() => {
                Some(uri.clone())
            }
            _ => None,
        };
        let unavailable = match link {
            Some(_) => strangers::OPEN_LINK,
            None => strangers::OPEN_IMAGE,
        };
        let waiting = state.is_none() && self.strangers.is_some();
        let ready = match state {
            Some(MediaState::Ready(image)) => {
                if framed {
                    crate::ui::attachments::paint_cover(
                        ui,
                        rect.shrink(1.0),
                        &key,
                        &image,
                        CornerRadius::same(7),
                    );
                    ui.painter()
                        .rect_stroke(rect, radius, border, egui::StrokeKind::Inside);
                } else {
                    crate::ui::attachments::paint_cover(ui, rect, &key, &image, CornerRadius::ZERO);
                }
                Some(image)
            }
            state => {
                ui.painter()
                    .rect_filled(rect, radius, theme::alpha(theme::muted(), 0.6));
                ui.painter()
                    .rect_stroke(rect, radius, border, egui::StrokeKind::Inside);
                if matches!(state, Some(MediaState::Failed) | None) && !waiting {
                    let label = if elsewhere.is_some() {
                        unavailable.to_owned()
                    } else {
                        unavailable_label(alt)
                    };
                    let label_font = theme::font(12.0, theme::Weight::Regular);
                    let text_width = widgets::text_width(ui, &label, label_font.clone())
                        .min(rect.width() - 38.0);
                    let left = rect.center().x - (text_width + 20.0) / 2.0;
                    theme::paint_icon(
                        ui,
                        "triangle-alert",
                        Rect::from_min_size(
                            Pos2::new(left, rect.center().y - 7.0),
                            Vec2::splat(14.0),
                        ),
                        14.0,
                        theme::muted_foreground(),
                    );
                    widgets::text_in(
                        ui,
                        Rect::from_min_size(
                            Pos2::new(left + 20.0, rect.center().y - 10.0),
                            Vec2::new(text_width + 1.0, 20.0),
                        ),
                        &label,
                        label_font,
                        theme::muted_foreground(),
                    );
                }
                None
            }
        };
        let response = ui.interact(rect, id.with("image"), Sense::click());
        if self.strangers.is_some() {
            show_focus(ui, &response, rect, 8);
            if let Some(address) = link
                && (ready.is_some() || elsewhere.is_some())
            {
                let label = match elsewhere {
                    Some(_) => unavailable,
                    None if alt.trim().is_empty() => "Image",
                    None => alt.trim(),
                };
                if let Some(address) = strangers::lead(ui, &response, label, address) {
                    self.open(Opened::Link(address));
                }
                return;
            }
        }
        let response = response.on_hover_text(source.tooltip().to_owned());
        if let Some(address) = elsewhere {
            widgets::name_button(&response, strangers::OPEN_IMAGE);
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                self.open(Opened::Link(address));
            }
            return;
        }
        if self.strangers.is_some() {
            let what = if ready.is_some() { "Show" } else { "Loading" };
            widgets::name_button(&response, &format!("{what} {}", source.name));
        }
        if ready.is_some() && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
        }
        if response.secondary_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            self.media_menu = Some((source.clone(), at));
        }
        if response.clicked()
            && let Some(image) = ready
        {
            self.opened_media = Some((source, image));
        }
    }

    /// `ChatMarkdownImageFallback`: an image that can never load, as an
    /// inline chip (`rounded-md border border-border/40 bg-muted/40 px-2
    /// py-1 text-xs`).
    fn image_unavailable_chip(&mut self, ui: &mut Ui, alt: &str) -> Rect {
        image_chip(ui, "triangle-alert", &unavailable_label(alt))
    }

    /// A remote image outside the answer's sources (ADR-0022), or a stranger's video: a chip that
    /// names its host and loads it when clicked. True on the click.
    fn click_chip(
        &mut self,
        ui: &mut Ui,
        verb: &str,
        icon: &str,
        (alt, uri): (&str, &str),
        id: egui::Id,
    ) -> bool {
        let label = click_label(verb, alt, uri);
        let chip = image_chip(ui, icon, &label);
        let response = ui
            .interact(chip, id.with("load-image"), Sense::click())
            .on_hover_text(uri);
        widgets::name_button(&response, &label);
        if self.strangers.is_some() {
            show_focus(ui, &response, chip, 6);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response.clicked()
    }
}

/// The room of an image or a video in a column of `width`: its own size, scaled down to fit;
/// before that is known, the shape of a screen.
fn fitted(natural: Option<(u32, u32)>, width: f32) -> Vec2 {
    const MAX: f32 = 480.0; // 30rem
    let limit = width.min(MAX);
    natural.map_or(Vec2::new(limit, (limit * 9.0 / 16.0).round()), |(w, h)| {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let scale = 1.0_f32.min(limit / w).min(MAX / h);
        Vec2::new((w * scale).round(), (h * scale).round())
    })
}

/// What the chip of an image that waits for a click says: what the click does, and the host it asks.
fn click_label(verb: &str, alt: &str, uri: &str) -> String {
    let host = pluto_core::media::remote_image_url(uri)
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default();
    match (alt.trim(), host.is_empty()) {
        ("", true) => verb.to_owned(),
        ("", false) => format!("{verb} from {host}"),
        (alt, true) => format!("{verb} · {alt}"),
        (alt, false) => format!("{verb} from {host} · {alt}"),
    }
}

fn unavailable_label(alt: &str) -> String {
    match alt {
        "" => "Image unavailable".to_owned(),
        alt => format!("Image unavailable · {alt}"),
    }
}

/// How wide the chip of an image is that says `label` whole.
fn chip_width(ui: &Ui, label: &str) -> f32 {
    let font = theme::font(12.0, theme::Weight::Regular);
    widgets::text_width(ui, label, font).ceil() + 37.0
}

/// A one-line chip in place of an image, an icon and a label; its rect.
fn image_chip(ui: &mut Ui, icon: &str, label: &str) -> Rect {
    let label_font = theme::font(12.0, theme::Weight::Regular);
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
    let text = widgets::galley_truncated(
        ui,
        label,
        label_font,
        theme::muted_foreground(),
        16.0,
        row.width() - 36.0,
    );
    let chip = Rect::from_min_size(row.min, Vec2::new(text.size().x + 16.0 + 20.0, 26.0));
    ui.painter().rect_filled(
        chip,
        CornerRadius::same(6),
        theme::alpha(theme::muted(), 0.4),
    );
    ui.painter().rect_stroke(
        chip,
        CornerRadius::same(6),
        egui::Stroke::new(1.0, theme::alpha(theme::border(), 0.4)),
        egui::StrokeKind::Inside,
    );
    theme::paint_icon(
        ui,
        icon,
        Rect::from_min_size(
            Pos2::new(chip.left() + 8.0, chip.center().y - 7.0),
            Vec2::splat(14.0),
        ),
        14.0,
        theme::muted_foreground(),
    );
    let at = Pos2::new(chip.left() + 28.0, (chip.center().y - 8.0).round());
    ui.painter().galley(at, text, theme::muted_foreground());
    chip
}

/// A block of code, whole or a part of one.
struct Fence<'f> {
    language: &'f str,
    code: &'f str,
    meta: &'f str,
    part: Option<&'f CodePart>,
}

impl Markdown<'_> {
    /// The diagram view: Show code and Copy over the diagram, scaled down
    /// to the column; "Rendering diagram" meanwhile. False when it cannot
    /// render (the code shows, under the error).
    fn mermaid_block(&mut self, ui: &mut Ui, code: &str, width: f32, id: egui::Id) -> bool {
        use crate::ui::md_mermaid::{Diagram, diagram};
        let (key, state) = diagram(ui.ctx(), code);
        match state {
            Diagram::Rendering => {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 144.0), Sense::hover());
                widgets::text_in(
                    ui,
                    Rect::from_center_size(
                        rect.center(),
                        Vec2::new(
                            widgets::text_width(
                                ui,
                                "Rendering diagram",
                                font(12.0, Weight::Regular),
                            ) + 1.0,
                            16.0,
                        ),
                    ),
                    "Rendering diagram",
                    font(12.0, Weight::Regular),
                    theme::muted_foreground(),
                );
                true
            }
            Diagram::Failed(error) => {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::hover());
                widgets::text_in(
                    ui,
                    rect,
                    &format!("Unable to render diagram: {error}"),
                    font(12.0, Weight::Regular),
                    theme::error(),
                );
                false
            }
            Diagram::Ready { image, size } => {
                let (bar, _) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
                let copy = Rect::from_min_size(
                    Pos2::new(bar.right() - 6.0 - 24.0, bar.top() + 6.0),
                    Vec2::splat(24.0),
                );
                widgets::copy_button(
                    ui,
                    copy,
                    id.with("copy"),
                    "Copy code",
                    "Copied",
                    theme::muted_foreground(),
                    1.2,
                    false,
                    || code.to_owned(),
                );
                let toggle = Rect::from_min_size(
                    Pos2::new(copy.left() - 2.0 - 24.0, copy.top()),
                    Vec2::splat(24.0),
                );
                if widgets::icon_button(
                    ui,
                    toggle,
                    id.with("mermaid-toggle"),
                    "code-xml",
                    12.0,
                    theme::muted_foreground(),
                    "Show code",
                )
                .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(id.with("mermaid-code"), true));
                }
                let scale = (width / size.x).min(1.0);
                let shown = size * scale;
                let (row, _) = ui.allocate_exact_size(Vec2::new(width, shown.y), Sense::hover());
                let rect = Rect::from_center_size(row.center(), shown);
                let texture = crate::ui::md_mermaid::texture(ui.ctx(), key, &image);
                ui.painter().image(
                    texture.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                if ui
                    .interact(rect, id.with("expand-diagram"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::ZoomIn)
                    .on_hover_text("Expand diagram")
                    .clicked()
                {
                    crate::ui::md_mermaid::expand(ui.ctx(), key, &image);
                }
                self.note_width(row.right());
                true
            }
        }
    }

    fn code_block(&mut self, ui: &mut Ui, fence: Fence<'_>, width: f32, id: egui::Id) {
        let Fence {
            language,
            code,
            meta,
            part,
        } = fence;
        // A Mermaid fence shows its diagram once it renders; its toggle
        // turns it back into code.
        let mermaid =
            language.eq_ignore_ascii_case("mermaid") && !code.trim().is_empty() && part.is_none();
        let code_key = id.with("mermaid-code");
        // A stranger's is drawn when the owner asks for it.
        let show_code = ui
            .data(|d| d.get_temp::<bool>(code_key))
            .unwrap_or(self.strangers.is_some());
        if mermaid
            && !self.streaming
            && self.find.is_none()
            && !show_code
            && self.mermaid_block(ui, code, width, id)
        {
            return;
        }
        let line_height = theme::code_line(17.875); // 13px × leading-snug
        let inner_width = width - 2.0 - 28.8;
        // Wrapped by default (`wordWrap`), each block on its own after a
        // click; unwrapped lines scroll sideways.
        let wrap_id = id.with("wrap");
        // Parts always wrap: each would scroll on its own.
        let wrapped = part.is_some()
            || ui
                .data(|d| d.get_temp::<bool>(wrap_id))
                .unwrap_or(self.word_wrap);
        let mut job = LayoutJob::default();
        // Plain until the worker has highlighted it: the same glyphs, so
        // nothing moves when the colors arrive.
        let plain = [(code.to_owned(), crate::highlight::plain())];
        let spans = self.highlighter.spans(code, language).unwrap_or(&plain);
        for (text, color) in spans {
            job.append(
                text,
                0.0,
                widgets::format(theme::code_font(), *color, line_height),
            );
        }
        job.wrap.max_width = if wrapped { inner_width } else { f32::INFINITY };
        let galley = widgets::center_rows(ui.fonts_mut(|f| f.layout_job(job)));
        let (first, last) = part.map_or((true, true), |part| (part.first, part.last));
        let above = if first { 1.0 + 30.0 + 12.8 } else { 0.0 };
        let below = if last { 12.8 + 1.0 } else { 0.0 };
        let height = above + galley.size().y + below;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let (top, bottom) = (if first { 10 } else { 0 }, if last { 10 } else { 0 });
        let corners = CornerRadius {
            nw: top,
            ne: top,
            sw: bottom,
            se: bottom,
        };
        ui.painter()
            .rect_filled(rect, corners, theme::control_surface());
        if !first {
            let pos = rect.min + Vec2::new(1.0 + 14.4, 0.0);
            widgets::selectable_galley(ui, id.with("code"), pos, galley, theme::foreground());
            return;
        }
        // Header: the fence's title (or its language), then Wrap, Run, Copy.
        let header_color = theme::alpha(theme::code_foreground(), 0.72);
        let header = Rect::from_min_size(
            rect.min + Vec2::new(13.0, 7.0),
            Vec2::new((width - 13.0 - 100.0).max(40.0), 24.0),
        );
        if let Some(title) = fence_title(meta) {
            let (icon, color) = crate::ui::files::file_icon(&title);
            theme::paint_icon(
                ui,
                icon,
                Rect::from_min_size(header.min, Vec2::new(14.0, 24.0)),
                14.0,
                color,
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(header.min + Vec2::new(20.0, 0.0), header.max),
                &title,
                theme::mono(11.0),
                header_color,
            );
        } else if let Some((icon, color)) = language_icon(language) {
            let icon_rect = Rect::from_min_size(header.min, Vec2::new(14.0, 24.0));
            theme::paint_icon(ui, icon, icon_rect, 14.0, color);
            ui.interact(icon_rect, id.with("language"), Sense::hover())
                .on_hover_text(language);
        } else {
            widgets::text_in(ui, header, language, theme::mono(11.0), header_color);
        }
        let copy = Rect::from_min_size(
            Pos2::new(rect.right() - 31.0, rect.top() + 7.0),
            Vec2::splat(24.0),
        );
        let mut left = copy.left() - 2.0;
        // "Run in terminal": a single closed shell command in an answer.
        if self.can_run_shell && runnable_shell(language, code) {
            let run = Rect::from_min_size(Pos2::new(left - 24.0, copy.top()), Vec2::splat(24.0));
            if widgets::icon_button(
                ui,
                run,
                id.with("run"),
                "play",
                12.0,
                theme::muted_foreground(),
                "Run in terminal",
            )
            .clicked()
            {
                self.run_command = Some(code.trim().to_owned());
            }
            left = run.left() - 2.0;
        }
        if mermaid && !self.streaming {
            let toggle = Rect::from_min_size(Pos2::new(left - 24.0, copy.top()), Vec2::splat(24.0));
            if widgets::icon_button(
                ui,
                toggle,
                id.with("mermaid-toggle"),
                "workflow",
                12.0,
                theme::muted_foreground(),
                "Show diagram",
            )
            .clicked()
            {
                ui.data_mut(|d| d.insert_temp(code_key, false));
            }
            left = toggle.left() - 2.0;
        }
        let copied = part.map_or(code, |part| &part.whole);
        widgets::copy_button(
            ui,
            copy,
            id.with("copy"),
            "Copy code",
            "Copied",
            theme::muted_foreground(),
            1.2,
            false,
            || copied.to_owned(),
        );
        let pos = rect.min + Vec2::new(1.0 + 14.4, above);
        if part.is_some() {
            widgets::selectable_galley(ui, id.with("code"), pos, galley, theme::foreground());
            return;
        }
        let wrap = Rect::from_min_size(Pos2::new(left - 24.0, copy.top()), Vec2::splat(24.0));
        let wrap_response = ui
            .interact(wrap, id.with("wrap-toggle"), Sense::click())
            .on_hover_text(if wrapped {
                "Disable line wrap"
            } else {
                "Wrap lines"
            });
        if wrapped {
            ui.painter()
                .rect_filled(wrap, CornerRadius::same(8), theme::muted());
        } else if wrap_response.hovered() {
            ui.painter()
                .rect_filled(wrap, CornerRadius::same(8), theme::accent());
        }
        theme::paint_icon(
            ui,
            "text-wrap",
            wrap,
            12.0,
            if wrapped {
                theme::foreground()
            } else {
                theme::muted_foreground()
            },
        );
        if wrap_response.clicked() {
            ui.data_mut(|d| d.insert_temp(wrap_id, !wrapped));
        }
        if wrapped || galley.size().x <= inner_width {
            let marks = self.find.as_mut().map(|find| find.mark(ui, pos, &galley));
            if let Some(said) = &mut self.said {
                said.tint(ui, pos, &*galley, id.with("code"));
            }
            widgets::selectable_galley(
                ui,
                id.with("code"),
                pos,
                galley.clone(),
                theme::foreground(),
            );
            if let Some(marks) = &marks {
                FindMarks::recolor(ui, pos, &galley, marks);
            }
        } else {
            // Long lines scroll sideways inside the block.
            let area = Rect::from_min_size(pos, Vec2::new(inner_width, galley.size().y + 8.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
            egui::ScrollArea::horizontal()
                .id_salt(id.with("scroll"))
                .show(&mut child, |ui| {
                    let (inner, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
                    if let Some(said) = &mut self.said {
                        said.tint(ui, inner.min, &*galley, id.with("code"));
                    }
                    widgets::selectable_galley(
                        ui,
                        id.with("code"),
                        inner.min,
                        galley.clone(),
                        theme::foreground(),
                    );
                });
        }
        ui.ctx()
            .plugin::<widgets::CopyCleanup>()
            .lock()
            .recipes
            .insert(
                id.with("code"),
                Arc::new(md_copy::Recipe {
                    kind: md_copy::Kind::Code {
                        language: language.to_owned(),
                    },
                    prefixes: self.prefixes.clone(),
                    piece: id.with("code"),
                    segments: Vec::new(),
                }),
            );
    }

    fn table(
        &mut self,
        ui: &mut Ui,
        alignments: &[Alignment],
        head: &[Vec<Inline>],
        rows: &[Vec<Vec<Inline>>],
        width: f32,
        id: egui::Id,
    ) {
        let color = theme::alpha(theme::foreground(), 0.8);
        let columns = head.len().max(rows.iter().map(Vec::len).max().unwrap_or(0));
        if columns == 0 {
            return;
        }
        let cell_line = 19.5; // 12px × 1.625
        let suffixes = self.suffixes.clone();
        let sources = self.sources.clone();
        let highlight = self.highlight.clone();
        let strangers = self.strangers.is_some();
        let owner = self.chips().owner;
        let images = self.strangers.as_ref().and_then(Strangers::images);
        let mut find = self.find.take();
        let mut said = self.said.take();
        let mut chosen = None;
        let measure = |ui: &Ui, cell: &[Inline], weight| {
            let widths = cell_parts(cell).into_iter().map(|part| match part {
                CellPart::Words(inlines) => {
                    layout_inlines(
                        ui,
                        inlines,
                        12.0,
                        cell_line,
                        weight,
                        color,
                        f32::INFINITY,
                        Chips {
                            suffixes: &suffixes,
                            sources: &sources,
                            strangers,
                            owner,
                        },
                    )
                    .galley
                    .size()
                    .x
                }
                CellPart::Image(picture) => {
                    strangers::room(ui, images.as_deref(), picture, CELL_MAX - 24.0).x
                }
            });
            widths.fold(0.0, f32::max)
        };
        // Expanded cells wrap within 384px; collapsed ones keep one line,
        // cut at 384px. Headers never wrap. Starts as `wordWrap` says.
        let expanded_key = id.with("table-expanded");
        let expanded = ui
            .data(|d| d.get_temp::<bool>(expanded_key))
            .unwrap_or(self.word_wrap);
        // Auto table layout (`width:100%; min-width:max-content`): columns
        // share the width by their content width; wider tables scroll. A cell
        // with a formula has no limit of its own.
        let most = |cell: &[Inline]| {
            if has_formula(cell) {
                f32::INFINITY
            } else {
                CELL_MAX
            }
        };
        let mut natural = vec![0.0f32; columns];
        for (i, cell) in head.iter().enumerate() {
            let w = measure(ui, cell, Weight::SemiBold) + 24.0;
            natural[i] = natural[i].max(if expanded { w } else { w.min(most(cell)) });
        }
        for row in rows {
            for (i, cell) in row.iter().enumerate() {
                natural[i] =
                    natural[i].max((measure(ui, cell, Weight::Regular) + 24.0).min(most(cell)));
            }
        }
        let total: f32 = natural.iter().sum();
        let widths: Vec<f32> = if total < width {
            natural
                .iter()
                .map(|w| w + (width - total) * (w / total))
                .collect()
        } else {
            natural.clone()
        };
        let table_width = total.max(width);
        let border = theme::overlay(0.036);
        let prefixes = self.prefixes.clone();
        let mut row_index = 0;
        let mut paint_row = |ui: &mut Ui, cells: &[Vec<Inline>], header: bool| {
            let row = row_index;
            row_index += 1;
            let pad_y = if header { 8.8 } else { 7.2 };
            let weight = if header {
                Weight::SemiBold
            } else {
                Weight::Regular
            };
            let lay = |ui: &Ui, i: usize, words: &[Inline]| {
                let wrap = match (header, expanded) {
                    (true, true) => f32::INFINITY,
                    (_, false) => {
                        return layout_line(
                            ui,
                            words,
                            cell_line,
                            weight,
                            color,
                            widths[i] - 24.0,
                            Chips {
                                suffixes: &suffixes,
                                sources: &sources,
                                strangers,
                                owner,
                            },
                        );
                    }
                    (false, true) => widths[i] - 24.0,
                };
                layout_inlines(
                    ui,
                    words,
                    12.0,
                    cell_line,
                    weight,
                    color,
                    wrap,
                    Chips {
                        suffixes: &suffixes,
                        sources: &sources,
                        strangers,
                        owner,
                    },
                )
            };
            // Each part of each cell, with its size.
            let laid: Vec<Vec<(CellPart<'_, Inlines>, Vec2)>> = (0..columns)
                .map(|i| {
                    let cell = cells.get(i).map(Vec::as_slice).unwrap_or(&[]);
                    let parts = cell_parts(cell).into_iter().map(|part| match part {
                        CellPart::Words(words) => {
                            let words = lay(ui, i, words);
                            // CSS line boxes are fractional; epaint rounds each row to whole pixels.
                            let height = match words.places.is_empty() {
                                true => words.galley.rows.len().max(1) as f32 * cell_line,
                                false => words.galley.size().y,
                            };
                            let size = Vec2::new(words.galley.size().x, height);
                            (CellPart::Words(words), size)
                        }
                        CellPart::Image(picture) => {
                            let width = widths[i] - 24.0;
                            let size = strangers::room(ui, images.as_deref(), picture, width);
                            (CellPart::Image(picture), size)
                        }
                    });
                    parts.collect()
                })
                .collect();
            let tallest = laid.iter().map(|parts| {
                let heights: f32 = parts.iter().map(|(_, size)| size.y).sum();
                heights + strangers::IMAGE_GAP * parts.len().saturating_sub(1) as f32
            });
            let height = tallest.fold(cell_line, f32::max) + pad_y * 2.0 + 1.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(table_width, height), Sense::hover());
            let mut x = rect.left();
            for (i, parts) in laid.iter().enumerate() {
                let mut top = rect.top() + pad_y;
                // A stranger's links keep the keyboard while the page scrolls under them.
                let line = match strangers {
                    true => row as i32,
                    false => rect.top() as i32,
                };
                let own = id.with(("cell", header, i, line));
                for (index, (part, size)) in parts.iter().enumerate() {
                    let offset = match alignments.get(i) {
                        Some(Alignment::Right) => widths[i] - 12.0 - size.x,
                        Some(Alignment::Center) => (widths[i] - size.x) / 2.0,
                        _ => 12.0,
                    };
                    let at = Pos2::new(x + offset, top);
                    let own = if index == 0 { own } else { own.with(index) };
                    let opened = match part {
                        CellPart::Words(words) => paint_inlines(
                            ui,
                            at,
                            words,
                            own,
                            Copied {
                                kind: md_copy::Kind::Cell {
                                    table: id,
                                    row,
                                    alignment: alignments
                                        .get(i)
                                        .copied()
                                        .unwrap_or(Alignment::None),
                                },
                                prefixes: prefixes.clone(),
                                piece: read_aloud::cell_piece(id, row, i),
                            },
                            Marks {
                                quote: highlight.as_ref(),
                                find: find.as_mut(),
                                said: said.as_mut(),
                                pressed: false,
                            },
                        ),
                        CellPart::Image(picture) => {
                            let place = Rect::from_min_size(at, *size);
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(place));
                            self.image_block(&mut child, picture, size.x, own);
                            None
                        }
                    };
                    if opened.is_some() {
                        chosen = opened;
                    }
                    top += size.y + strangers::IMAGE_GAP;
                }
                x += widths[i];
            }
            ui.painter().rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), (rect.bottom() - 0.5).round()),
                    Vec2::new(rect.width(), 1.0),
                ),
                0.0,
                border,
            );
        };
        let mut paint_all = |ui: &mut Ui| {
            if !head.is_empty() {
                paint_row(ui, head, true);
            }
            for row in rows {
                paint_row(ui, row, false);
            }
        };
        if table_width > width + 0.5 {
            let area = Rect::from_min_size(ui.cursor().min, Vec2::new(width, f32::INFINITY));
            ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt(id.with("table-scroll"))
                    .show(ui, |ui| match strangers {
                        true => follow_keyboard(ui, area, paint_all),
                        false => paint_all(ui),
                    });
            });
        } else {
            paint_all(ui);
        }
        self.find = find;
        self.said = said;
        if let Some(opened) = chosen {
            self.open(opened);
        }
        // Toolbar: expand toggle (expanded by default) and copy.
        ui.add_space(2.0);
        let (bar, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
        let expand = Rect::from_min_size(bar.min, Vec2::splat(24.0));
        if expanded {
            ui.painter()
                .rect_filled(expand, CornerRadius::same(8), theme::muted());
        }
        if widgets::icon_button(
            ui,
            expand,
            id.with("table-expand"),
            if expanded { "minimize-2" } else { "maximize-2" },
            12.0,
            if expanded {
                theme::foreground()
            } else {
                theme::muted_foreground()
            },
            if expanded {
                "Collapse table cells"
            } else {
                "Expand table cells"
            },
        )
        .clicked()
        {
            ui.data_mut(|d| d.insert_temp(expanded_key, !expanded));
        }
        // Copy opens "Copy as Markdown" / "Copy as CSV"; the check shows 1.2s.
        let copy = Rect::from_min_size(Pos2::new(bar.right() - 24.0, bar.top()), Vec2::splat(24.0));
        let menu_id = format!("table-copy-{id:?}");
        let copied_key = id.with("table-copied");
        let open_key = id.with("table-menu");
        let now = ui.input(|i| i.time);
        let copied = ui
            .data(|d| d.get_temp::<f64>(copied_key))
            .map(|at| 1.2 - (now - at))
            .filter(|left| *left > 0.0);
        if let Some(left) = copied {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        let mut open: Option<String> = ui.data(|d| d.get_temp(open_key)).flatten();
        if widgets::icon_button(
            ui,
            copy,
            id.with("table-copy"),
            if copied.is_some() { "check" } else { "copy" },
            12.0,
            theme::muted_foreground(),
            if copied.is_some() {
                "Copied"
            } else {
                "Copy table"
            },
        )
        .clicked()
        {
            open = if open.is_some() {
                None
            } else {
                Some(menu_id.clone())
            };
        }
        let entries = [
            widgets::MenuEntry::Item(widgets::MenuItem::new("Copy as Markdown")),
            widgets::MenuEntry::Item(widgets::MenuItem::new("Copy as CSV")),
        ];
        if let Some(choice) =
            widgets::menu_aligned(ui, &mut open, &menu_id, copy, false, true, &entries)
        {
            let text = if choice == 0 {
                table_markdown(alignments, head, rows)
            } else {
                table_csv(head, rows)
            };
            ui.ctx().copy_text(text);
            ui.data_mut(|d| d.insert_temp(copied_key, now));
            open = None;
        }
        ui.data_mut(|d| d.insert_temp(open_key, open));
    }
}

/// What of a table's cell is drawn apart, one below the other: its words, laid out or not, and each
/// image of a stranger's.
enum CellPart<'c, W> {
    Words(W),
    Image(&'c Picture),
}

fn cell_parts(cell: &[Inline]) -> Vec<CellPart<'_, &[Inline]>> {
    let image = |inline: &Inline| matches!(inline, Inline::Image(_));
    if !cell.iter().any(image) {
        return vec![CellPart::Words(cell)];
    }
    let runs = cell.chunk_by(|one, next| !image(one) && !image(next));
    runs.map(|run| match run {
        [Inline::Image(picture)] => CellPart::Image(picture),
        words => CellPart::Words(words),
    })
    .collect()
}

/// `serializeTableElementToMarkdown`: pipe rows with the alignment separator
/// after the header, cells as inline markdown on one line.
fn table_markdown(
    alignments: &[Alignment],
    head: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
) -> String {
    let cell = |inlines: &[Inline]| {
        inline_markdown(inlines)
            .split('\n')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .replace('|', "\\|")
    };
    let row = |cells: &[Vec<Inline>]| {
        let cells: Vec<String> = cells.iter().map(|c| cell(c)).collect();
        format!("| {} |", cells.join(" | "))
    };
    let separator: Vec<&str> = (0..head.len())
        .map(|i| match alignments.get(i) {
            Some(Alignment::Center) => ":---:",
            Some(Alignment::Right) => "---:",
            _ => "---",
        })
        .collect();
    std::iter::once(row(head))
        .chain(std::iter::once(format!("| {} |", separator.join(" | "))))
        .chain(rows.iter().map(|r| row(r)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `serializeTableElementToCsv`: the cells' text, quoted when needed.
fn table_csv(head: &[Vec<Inline>], rows: &[Vec<Vec<Inline>>]) -> String {
    let cell = |inlines: &[Inline]| {
        let text = plain(inlines)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if text.contains(['"', ',', '\n']) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text
        }
    };
    std::iter::once(head)
        .chain(rows.iter().map(Vec::as_slice))
        .map(|cells| cells.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Inline markdown for copying (`serializeNode`): emphasis markers, links
/// with an http(s) target, code spans; file chips as their code span.
pub(crate) fn inline_markdown(inlines: &[Inline]) -> String {
    // `wrapInlineMarker`: surrounding whitespace stays outside the markers.
    let wrap = |text: &str, marker: &str| {
        let core = text.trim();
        if core.is_empty() {
            return text.to_owned();
        }
        let start = &text[..text.len() - text.trim_start().len()];
        let end = &text[text.trim_end().len()..];
        format!("{start}{marker}{core}{marker}{end}")
    };
    // `wrapInlineCode`: a fence longer than any backtick run inside.
    let code = |text: &str| {
        let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat(if longest > 0 { longest + 1 } else { 1 });
        let pad = if text.starts_with('`') || text.ends_with('`') {
            " "
        } else {
            ""
        };
        format!("{fence}{pad}{text}{pad}{fence}")
    };
    let styled = |mut out: String, style: &Style| {
        if style.strike {
            out = wrap(&out, "~~");
        }
        if style.italic {
            out = wrap(&out, "*");
        }
        if style.bold {
            out = wrap(&out, "**");
        }
        match &style.link {
            Some(href) if href.starts_with("http://") || href.starts_with("https://") => {
                let label = out.trim();
                if label == href {
                    href.clone()
                } else {
                    format!("[{label}]({href})")
                }
            }
            _ => out,
        }
    };
    inlines
        .iter()
        .map(|inline| match inline {
            Inline::Text(text, style) => styled(text.clone(), style),
            Inline::Math(formula, style) => styled(formula.markdown(), style),
            Inline::Code(text) => code(text),
            Inline::File(file) => code(&file.written()),
            Inline::Citation(citation) => citation.serialize(),
            Inline::Context { kind, id, .. } if kind == "skill" => format!("${id}"),
            Inline::Context { kind, label, id } => {
                // A pull request shows by its state; its link names the context kind.
                let kind = if kind.starts_with("pr-") {
                    "review-comment"
                } else {
                    kind
                };
                crate::ui::composer_context::format_reference(kind, id, label)
            }
            Inline::Image(picture) => format!("![{}]({})", picture.alt, picture.src),
            Inline::Break => "\n".to_owned(),
        })
        .collect()
}

fn plain(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|i| match i {
            Inline::Text(t, _) | Inline::Code(t) => t.clone(),
            Inline::File(file) => file.written(),
            Inline::Citation(citation) => citation.text.clone(),
            Inline::Context { label, .. } => label.clone(),
            Inline::Image(picture) => picture.alt.clone(),
            Inline::Math(formula, _) if formula.display => format!(" {} ", formula.line()),
            Inline::Math(formula, _) => formula.line(),
            Inline::Break => " ".to_owned(),
        })
        .collect()
}

fn has_formula(inlines: &[Inline]) -> bool {
    inlines
        .iter()
        .any(|inline| matches!(inline, Inline::Math(..)))
}

fn margins(block: &Block) -> (f32, f32) {
    match block {
        Block::Heading(..) => (20.0, 8.0),
        Block::Rule => (16.0, 16.0),
        Block::Footnotes(_) => (20.0, BLOCK_MARGIN),
        Block::Alert(..) => (4.0, 4.0),
        Block::Details { .. } => (8.0, 8.0),
        Block::Group { blocks, .. } => {
            let mut drawn = blocks.iter().filter(|b| !matches!(b, Block::Anchor(_)));
            let first = drawn.next().map_or(0.0, |block| margins(block).0);
            (first, blocks.last().map_or(0.0, |block| margins(block).1))
        }
        _ => (BLOCK_MARGIN, BLOCK_MARGIN),
    }
}

trait RoundUi {
    fn round_ui(self) -> f32;
}

impl RoundUi for f32 {
    fn round_ui(self) -> f32 {
        (self * 10.0).round() / 10.0
    }
}

/// Pierre file-type icon for a fence language, with its dark-theme color
/// (`--trees-file-icon-color-*`). Languages without one show their name.
pub(crate) fn language_icon(language: &str) -> Option<(&'static str, Color32)> {
    let orange = Color32::from_rgb(0xff, 0xa3, 0x59);
    let yellow = Color32::from_rgb(0xff, 0xd4, 0x52);
    let green = Color32::from_rgb(0x5e, 0xcc, 0x71);
    let cyan = Color32::from_rgb(0x68, 0xcd, 0xf2);
    let blue = Color32::from_rgb(0x69, 0xb1, 0xff);
    let indigo = Color32::from_rgb(0x9d, 0x6a, 0xfb);
    let purple = Color32::from_rgb(0xd5, 0x68, 0xea);
    let pink = Color32::from_rgb(0xff, 0x67, 0x8d);
    let red = Color32::from_rgb(0xff, 0x67, 0x62);
    Some(match language.to_lowercase().as_str() {
        "rust" | "rs" => ("lang-rust", orange),
        "ts" | "typescript" | "mts" | "cts" => ("lang-typescript", blue),
        "js" | "javascript" | "mjs" | "cjs" => ("lang-javascript", yellow),
        "tsx" | "jsx" => ("lang-react", cyan),
        "py" | "python" => ("lang-python", blue),
        "sh" | "bash" | "zsh" | "shell" | "console" => ("lang-bash", green),
        "json" | "jsonc" => ("lang-json", orange),
        "md" | "markdown" => ("lang-markdown", green),
        "css" => ("lang-css", indigo),
        "html" => ("lang-html", orange),
        "go" => ("lang-go", cyan),
        "c" | "h" => ("lang-c", blue),
        "cpp" | "c++" | "cc" | "hpp" => ("lang-cpp", blue),
        "rb" | "ruby" => ("lang-ruby", red),
        "swift" => ("lang-swift", orange),
        "zig" => ("lang-zig", orange),
        "yml" | "yaml" => ("lang-yml", red),
        "sql" => ("lang-database", purple),
        "vue" => ("lang-vue", green),
        "svelte" => ("lang-svelte", red),
        "scss" | "sass" => ("lang-sass", pink),
        "graphql" | "gql" => ("lang-graphql", pink),
        "dockerfile" | "docker" => ("lang-docker", blue),
        "svg" => ("lang-svg", orange),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "ico" | "icns" | "tif"
        | "tiff" => ("lang-image", pink),
        _ => return None,
    })
}

/// `extractFenceTitle`: a `title=`/`file=`/`filename=` value, else the
/// first token that looks like a file name with an extension.
fn fence_title(meta: &str) -> Option<String> {
    let meta = meta.trim();
    if meta.is_empty() {
        return None;
    }
    let lower = meta.to_ascii_lowercase();
    for key in ["title=", "filename=", "file="] {
        let mut from = 0;
        while let Some(found) = lower[from..].find(key) {
            let at = from + found;
            // The key starts a token.
            if at == 0 || meta[..at].ends_with(char::is_whitespace) {
                let value = &meta[at + key.len()..];
                let parsed = match value.chars().next() {
                    Some(q @ ('"' | '\'')) => value[1..].split(q).next().map(str::to_owned),
                    _ => value.split_whitespace().next().map(str::to_owned),
                };
                if let Some(title) = parsed.filter(|t| !t.is_empty()) {
                    return Some(title);
                }
            }
            from = at + key.len();
        }
    }
    meta.split_whitespace()
        .find(|token| {
            let first = token
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '@');
            let allowed = token
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '@' | '.' | '/' | '-'));
            let extension = token.rsplit_once('.').is_some_and(|(stem, ext)| {
                !stem.is_empty()
                    && !ext.is_empty()
                    && ext.chars().all(|c| c.is_ascii_alphanumeric())
            });
            first && allowed && extension
        })
        .map(str::to_owned)
}

/// A fence "Run in terminal" can take: a shell language and one plain
/// command line (no control or format characters, no continuation).
fn runnable_shell(language: &str, code: &str) -> bool {
    matches!(language, "sh" | "bash" | "zsh" | "fish" | "shell" | "powershell" | "pwsh")
        && !code.trim().is_empty()
        && !code.trim_end().ends_with('\\')
        && !code
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
}

/// Fuzzing's entry point (`crate::fuzzing::answer`): an answer's markdown through the whole
/// parse, its headings' slugs, its fences' titles and commands, and a search in it.
#[cfg(any(test, feature = "fuzzing"))]
pub(crate) fn fuzz(text: &str, query: &str, line_breaks: bool) {
    let _ = parse_with(text, line_breaks);
    let _ = heading_slug(text);
    let _ = fence_title(query);
    let _ = runnable_shell(query, text);
    let _ = language_icon(query);
    // Char ranges, not byte ranges.
    let chars = text.chars().count();
    for range in find_occurrences(text, &fold_find_case(query)) {
        assert!(
            range.start < range.end && range.end <= chars,
            "{range:?} of {chars}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(inlines: &[Inline]) -> Vec<(String, Option<String>)> {
        inlines
            .iter()
            .filter_map(|i| match i {
                Inline::Text(t, style) => Some((t.clone(), style.link.clone())),
                _ => None,
            })
            .collect()
    }

    /// How many blocks deep `blocks` nest.
    fn nesting(blocks: &[Block]) -> usize {
        let children = |block: &Block| match block {
            Block::Quote(children) | Block::Alert(_, children) => nesting(children),
            Block::Details { blocks, .. } => nesting(blocks),
            Block::List { items, .. } => items.iter().map(|item| nesting(item)).max().unwrap_or(0),
            Block::Footnotes(list) => nesting(std::slice::from_ref(list)),
            _ => 0,
        };
        blocks
            .iter()
            .map(|block| 1 + children(block))
            .max()
            .unwrap_or(0)
    }

    /// The parser and the renderer recurse once a level: an answer nesting 100,000 quotes, lists
    /// or `<details>` would overflow the stack. Past the limit, levels join their parent.
    #[test]
    fn deep_nesting_is_flattened_past_the_limit() {
        for text in [
            format!("{}x", ">".repeat(100_000)),
            format!("{}x", "- ".repeat(50_000)),
            format!("{}x", "<details>\n\n".repeat(10_000)),
        ] {
            let blocks = parse_with(&text, false);
            assert!(nesting(&blocks) <= 2 * MAX_NESTING, "{}", nesting(&blocks));
        }
        let shallow = parse_with("> > a", false);
        let [Block::Quote(outer)] = shallow.as_slice() else {
            panic!("{shallow:?}")
        };
        assert!(matches!(outer.as_slice(), [Block::Quote(_)]), "{outer:?}");
    }

    #[test]
    fn a_chip_after_a_soft_break_keeps_its_own_section() {
        // egui merges a section into the previous one of the same format:
        // the text and its soft break became one section, and the file chip
        // after them took the section of the space that follows its label.
        let blocks = parse_with("Here :\n`/fixture/out/pluto-arm64-v8a.apk`", false);
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!("{blocks:?}")
        };
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut laid = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            laid = Some(layout_inlines(
                ui,
                inlines,
                14.0,
                20.0,
                Weight::Regular,
                Color32::WHITE,
                600.0,
                Chips {
                    suffixes: &HashMap::new(),
                    sources: &HashSet::new(),
                    strangers: false,
                    owner: math::Owner::default(),
                },
            ));
        });
        output.textures_delta.clear();
        let laid = laid.unwrap();
        let text = &laid.galley.job.text;
        let at = text.find("pluto").unwrap();
        let section = char_sections(&laid.galley)[text[..at].chars().count()];
        assert!(
            matches!(laid.files.get(section), Some(Some(_))),
            "the label's section {section} is not the chip's: {:?}",
            laid.galley.job.sections
        );
    }

    #[test]
    fn alerts_footnotes_and_bare_urls_follow_gfm() {
        let blocks = parse_with(
            "> [!WARNING]\n> Careful.\n\nSee https://example.dev/a). Done[^1].\n\n[^1]: The note.",
            false,
        );
        assert!(matches!(&blocks[0], Block::Alert("warning", children) if children.len() == 1));
        assert!(matches!(&blocks[1], Block::Anchor(id) if id == "fnref-1"));
        let Block::Paragraph(inlines) = &blocks[2] else {
            panic!("{blocks:?}")
        };
        let links = texts(inlines);
        assert!(links.contains(&(
            "https://example.dev/a".into(),
            Some("https://example.dev/a".into())
        )));
        assert!(links.iter().any(|(t, _)| t == "1"));
        assert!(matches!(&blocks[3], Block::Footnotes(list)
            if matches!(list.as_ref(), Block::List { start: Some(1), items } if items.len() == 1)));
        // A definition nothing refers to is left out.
        let unreferenced = parse_with("Text.\n\n[^x]: Unused.", false);
        assert_eq!(unreferenced.len(), 1);
    }

    /// No space follows them: the rest of the sentence is no part of the address.
    #[test]
    fn a_bare_url_ends_at_the_marks_of_other_scripts() {
        let linked = |text: &str| {
            let blocks = parse_with(text, false);
            let Block::Paragraph(inlines) = &blocks[0] else {
                panic!("{blocks:?}")
            };
            let mut all = texts(inlines).into_iter();
            let link = all.find(|(_, link)| link.is_some()).expect("a link");
            let after: String = all.map(|(text, _)| text).collect();
            (link.0, link.1.unwrap(), after)
        };
        for (address, rest) in [
            ("https://example.com/api/v2", "。不要安装旧版。"),
            ("https://example.com/api/v2", "؟لا تثبت الإصدار القديم."),
            ("https://example.com/a", "，然后重启"),
            ("https://example.com/a", "）。"),
            // What GFM leaves out before the mark stays out.
            ("https://example.com/a", ".」と"),
        ] {
            let wished = (address.to_owned(), address.to_owned(), rest.to_owned());
            assert_eq!(linked(&format!("下载 {address}{rest}")), wished);
        }
        // After another letter than ASCII's, the mark may be the address's own.
        for address in [
            "https://ja.wikipedia.org/wiki/東京（曖昧）",
            "https://example.dev/９",
        ] {
            assert_eq!(linked(address).0, address);
        }
    }

    #[test]
    fn mail_literals_and_heading_anchors_follow_gfm() {
        let blocks = parse_with(
            "Write to dev.team+x@pluto.example. Or https://a.dev/u@b.c",
            false,
        );
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!("{blocks:?}")
        };
        let links = texts(inlines);
        assert!(links.contains(&(
            "dev.team+x@pluto.example".into(),
            Some("mailto:dev.team+x@pluto.example".into())
        )));
        assert!(
            !links
                .iter()
                .any(|(_, l)| l.as_deref() == Some("mailto:u@b.c"))
        );
        assert_eq!(heading_slug(" Set up: the CLI! "), "set-up-the-cli");
        let blocks = parse_with(
            "# Setup

## Setup

See[^n].

[^n]: Note.",
            false,
        );
        let anchors: Vec<&str> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Anchor(id) => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(anchors, ["setup", "setup-1", "fnref-n"]);
        let Some(Block::Footnotes(list)) = blocks.last() else {
            panic!("{blocks:?}")
        };
        let Block::List { items, .. } = list.as_ref() else {
            panic!("{list:?}")
        };
        assert!(matches!(&items[0][0], Block::Anchor(id) if id == "fn-n"));
        // The back-reference returns to the reference's paragraph.
        assert!(
            blocks
                .iter()
                .any(|b| matches!(b, Block::Anchor(id) if id == "fnref-n"))
        );
        let Block::Paragraph(note) = &items[0][1] else {
            panic!("{items:?}")
        };
        assert!(texts(note).contains(&("\u{21a9}".into(), Some("#user-content-fnref-n".into()))));
    }

    #[test]
    fn answers_keep_sanitized_html_and_user_text_shows_it() {
        let blocks = parse_with(
            "Press <kbd>Ctrl</kbd> <b>now</b><script>x</script>\n\n<details>\n<summary>More</summary>\n\nHidden text\n\n</details>",
            false,
        );
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert!(
            inlines
                .iter()
                .any(|i| matches!(i, Inline::Code(c) if c == "Ctrl"))
        );
        assert!(
            inlines
                .iter()
                .any(|i| matches!(i, Inline::Text(t, s) if t == "now" && s.bold))
        );
        assert!(!texts(inlines).iter().any(|(t, _)| t.contains('x')));
        assert!(
            matches!(&blocks[1], Block::Details { summary, open: false, blocks }
            if texts(summary)[0].0 == "More" && blocks.len() == 1)
        );
        let user = parse_with("a <b>b</b>", true);
        let Block::Paragraph(inlines) = &user[0] else {
            panic!()
        };
        assert!(texts(inlines).iter().any(|(t, _)| t == "<b>"));
    }

    #[test]
    fn remote_images_outside_the_sources_wait_for_a_click() {
        use egui_kittest::Harness;
        let answer =
            "![chart](https://cdn.example.org/chart.png)\n\n![](https://docs.rs/a.png?token=1)";
        let mut harness = Harness::builder()
            .with_size(egui::vec2(720.0, 400.0))
            .build_ui(move |ui| {
                if ui.ctx().cumulative_frame_nr() == 0 {
                    theme::install(ui.ctx());
                    return;
                }
                let mut highlighter = crate::highlight::Highlighter::new(ui.ctx().clone());
                let mut markdown = Markdown::new(&mut highlighter, egui::Id::new("images"));
                markdown.sources = Arc::new(HashSet::from(["docs.rs".to_owned()]));
                markdown.show(ui, answer, 680.0);
            });
        harness.run_steps(2);
        let texts: Vec<String> = harness
            .output()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(
            texts
                .iter()
                .any(|t| t == "Load image from cdn.example.org · chart")
        );
        assert!(texts.iter().any(|t| t == "Load image from docs.rs"));
        for uri in [
            "https://cdn.example.org/chart.png",
            "https://docs.rs/a.png?token=1",
        ] {
            let key = format!("md-direct:{uri}");
            assert!(crate::ui::attachments::media_state(&key).is_none(), "{uri}");
        }
    }

    /// The text of a local server that answers one request with a PNG.
    fn serve_png_once() -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let uri = format!("http://{}/a.png", listener.local_addr().unwrap());
        let mut png = Vec::new();
        image::RgbaImage::new(1, 1)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                png.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&png).unwrap();
        });
        uri
    }

    #[test]
    fn an_image_the_rule_refused_while_loading_waits_for_a_click() {
        use crate::ui::attachments::{self, Fetch, MediaState};
        use egui_kittest::Harness;
        let waiting = serve_png_once();
        // Nothing is listening here: a real failure.
        let dead = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/a.png", listener.local_addr().unwrap())
        };
        let answer = format!("![chart]({waiting})\n\n![gone]({dead})");
        let mut harness = Harness::builder()
            .with_size(egui::vec2(720.0, 400.0))
            .build_ui(move |ui| {
                if ui.ctx().cumulative_frame_nr() == 0 {
                    theme::install(ui.ctx());
                    return;
                }
                let mut highlighter = crate::highlight::Highlighter::new(ui.ctx().clone());
                let mut markdown = Markdown::new(&mut highlighter, egui::Id::new("images"));
                markdown.show(ui, &answer, 680.0);
            });
        let wait_for = |harness: &mut Harness<'_>, key: &str, wanted: fn(&MediaState) -> bool| {
            for _ in 0..500 {
                harness.run_steps(1);
                if attachments::media_state(key).is_some_and(|state| wanted(&state)) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("{key} never reached the state");
        };
        // The rule refuses the automatic load of the first (its host is no
        // source); the second fails for real.
        let none = Arc::new(HashSet::new());
        attachments::load_direct(
            &format!("md-direct:{waiting}"),
            &waiting,
            Fetch::BySelf(none),
            &harness.ctx,
        );
        attachments::load_direct(
            &format!("md-direct:{dead}"),
            &dead,
            Fetch::Clicked,
            &harness.ctx,
        );
        wait_for(&mut harness, &format!("md-direct:{waiting}"), |s| {
            matches!(s, MediaState::Refused)
        });
        wait_for(&mut harness, &format!("md-direct:{dead}"), |s| {
            matches!(s, MediaState::Failed)
        });
        let shown = |harness: &Harness<'_>| -> Vec<(String, egui::Rect)> {
            harness
                .output()
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((
                        t.galley.text().to_owned(),
                        t.galley.rect.translate(t.pos.to_vec2()),
                    )),
                    _ => None,
                })
                .collect()
        };
        harness.run_steps(2);
        let texts = shown(&harness);
        let chip = texts
            .iter()
            .find(|(t, _)| t == "Load image from 127.0.0.1 · chart")
            .unwrap_or_else(|| panic!("{texts:?}"))
            .1;
        assert!(texts.iter().any(|(t, _)| t == "Image unavailable · gone"));
        assert!(!texts.iter().any(|(t, _)| t == "Image unavailable · chart"));
        // The click loads it with the plain GET.
        harness.event(egui::Event::PointerMoved(chip.center()));
        harness.run_steps(1);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: chip.center(),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        wait_for(&mut harness, &format!("md-direct:{waiting}"), |s| {
            matches!(s, MediaState::Ready(_))
        });
    }

    #[test]
    fn fence_titles_and_runnable_commands() {
        assert_eq!(
            fence_title(r#"title="src/main.rs" lines"#).as_deref(),
            Some("src/main.rs")
        );
        assert_eq!(fence_title("file=app.ts").as_deref(), Some("app.ts"));
        assert_eq!(
            fence_title("src/lib/a.ts {1,3}").as_deref(),
            Some("src/lib/a.ts")
        );
        assert_eq!(fence_title("showLineNumbers"), None);
        assert!(runnable_shell("bash", "cargo test --workspace"));
        assert!(!runnable_shell("bash", "cd a\ncargo test"));
        assert!(!runnable_shell("bash", "make \\"));
        assert!(!runnable_shell("rust", "cargo test"));
        assert!(!runnable_shell("Bash", "ls"));
    }
}
