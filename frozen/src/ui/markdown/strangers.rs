//! The text of people the owner did not choose: a description on a forge, its comments. It shows,
//! and does nothing by itself (ADR-0022, ADR-0072):
//!
//! - a path in it is a path, never a file of the server's machine: no chip of a file, a thread or
//!   a citation, no command to run, no box to tick;
//! - a link says where it goes before it opens, and is one to the web or to a mailbox;
//! - only the forge's own images load by themselves (ADR-0096);
//! - an image among words stands on a line of its own after them, whether it is in a paragraph, a
//!   list or a cell of a table; in a link, it opens the link once it is loaded;
//! - a character that would not show, or that reorders the others, is named;
//! - it is cut in blocks small enough to lay out only what is in view, whatever its size, and a
//!   long one is read beside the interface's thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Id, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use pluto_core::forge::{Body, Images, one_line};
use pluto_core::media::ImageSource;
use pluto_core::undrawn;
use url::Url;

use super::{
    BODY_LINE, Block, CodePart, FRAGMENT, Inline, Inlines, Markdown, Picture, Style, chip_width,
    click_label, fitted, fragment, parse_with, unavailable_label,
};
use crate::theme::{self, Weight, font};
use crate::ui::attachments::{Fetch, MediaState, Turn, image_size, media_state};
use crate::ui::in_view::Guess;
use crate::ui::settings_parts::show_focus;
use crate::ui::{video, widgets};

/// What is laid out at once when any of it is in view: of a paragraph, its characters and its
/// runs; of a cell, its characters; of code, its lines and its characters; of a table, its rows and
/// its columns; and the neighbours of a block.
const PIECE: usize = 2_000;
const CELL: usize = 600;
const RUNS: usize = 64;
const LINES: usize = 64;
const CODE: usize = 4_000;
const ROWS: usize = 24;
const COLUMNS: usize = 16;
const NEIGHBOURS: usize = 64;
/// How many images a cell shows.
const IMAGES: usize = 8;
/// Between an image and the words, or the image, before it.
pub(super) const IMAGE_GAP: f32 = 6.0;
/// The height of the chip of an image that waits.
const CHIP: f32 = 26.0;

/// Past it, a text is read on a thread of its own.
const LONG: usize = 32 * 1024;
/// Past either, the texts that were not drawn in the last frame are forgotten.
const KEPT: usize = 256;
const KEPT_BYTES: usize = 16 * 1024 * 1024;

/// What the frame of an image the forge did not give says.
pub(super) const OPEN_IMAGE: &str = "Image unavailable · Open in browser";
/// The same for an image in a link.
pub(super) const OPEN_LINK: &str = "Image unavailable · Open its link";

thread_local! {
    /// Whether the text being parsed is a stranger's.
    static READING: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn reading() -> bool {
    READING.get()
}

/// What sets a stranger's text apart while it is drawn.
#[derive(Default)]
pub(crate) struct Strangers {
    /// Where the forge keeps its images; without it, they all wait for a click.
    images: Option<Arc<Images>>,
    /// The address of a link that was clicked, for the caller to open.
    pub(crate) opened_link: Option<String>,
    /// The place in the text to scroll to, which was out of view when its link was clicked.
    seek: Option<String>,
}

impl Strangers {
    pub(crate) fn new(images: Option<Arc<Images>>) -> Self {
        Self {
            images,
            ..Self::default()
        }
    }

    /// Whether `block` holds the place looked for: it is drawn wherever it is.
    pub(super) fn seeks(&self, block: &Block) -> bool {
        self.seek.as_ref().is_some_and(|place| holds(block, place))
    }

    pub(super) fn seeking(&self) -> bool {
        self.seek.is_some()
    }

    pub(super) fn images(&self) -> Option<Arc<Images>> {
        self.images.clone()
    }

    pub(super) fn image_source(&self, source: &str) -> ImageSource {
        let address = address_of(self.images.as_deref(), source);
        address.map_or(ImageSource::Blocked, |url| ImageSource::Direct(url.into()))
    }

    /// How to load an image nobody clicked: `None` when it waits for a click, `Some(None)` when it
    /// waits for its turn.
    pub(super) fn fetch(&self, address: &str) -> Option<Option<Fetch>> {
        let images = self.images.as_ref()?;
        let own = images.own(&Url::parse(address).ok()?);
        own.then(|| Turn::take().map(|turn| Fetch::Forge(images.clone(), turn)))
    }
}

fn address_of(images: Option<&Images>, source: &str) -> Option<Url> {
    match images {
        Some(images) => images.address(source),
        None => pluto_core::media::remote_image_url(source),
    }
}

/// The room that `picture` takes in a column of `width`.
pub(super) fn room(ui: &Ui, images: Option<&Images>, picture: &Picture, width: f32) -> Vec2 {
    let chip = |label: &str| Vec2::new(chip_width(ui, label).min(width), CHIP);
    let Some(address) = address_of(images, &picture.src) else {
        return chip(&unavailable_label(&picture.alt));
    };
    let waits = |verb: &str| chip(&click_label(verb, &picture.alt, address.as_str()));
    if video::is_video_path(&picture.src) {
        let key = format!("md-video:{address}");
        return match video::known(&key) {
            true => fitted(video::natural_size(&key), width),
            false => waits("Load video"),
        };
    }
    let key = format!("md-direct:{address}");
    let own = images.is_some_and(|images| images.own(&address));
    match media_state(&key) {
        Some(MediaState::Refused) => waits("Load image"),
        None if !own => waits("Load image"),
        Some(MediaState::Ready(image)) => fitted(Some((image.width(), image.height())), width),
        _ => fitted(image_size(&key), width),
    }
}

fn holds(block: &Block, place: &str) -> bool {
    let any = |blocks: &[Block]| blocks.iter().any(|block| holds(block, place));
    match block {
        Block::Anchor(anchor) => anchor == place,
        Block::List { items, .. } => items.iter().any(|item| any(item)),
        Block::Quote(blocks) | Block::Alert(_, blocks) => any(blocks),
        Block::Group { blocks, .. } | Block::Details { blocks, .. } => any(blocks),
        Block::Footnotes(list) => holds(list, place),
        _ => false,
    }
}

/// Has the text of `root` scroll to `href` in its next frame.
pub(super) fn seek(ctx: &egui::Context, root: Id, href: String) {
    ctx.data_mut(|data| data.insert_temp(root.with(FRAGMENT), href));
    ctx.request_repaint();
}

impl Markdown<'_> {
    /// Draws `body` into the column that starts at the cursor.
    pub(crate) fn show_body(&mut self, ui: &mut Ui, body: &Body, width: f32) {
        self.id = self.id.with(body.key());
        let sought = ui
            .ctx()
            .data_mut(|data| data.remove_temp::<String>(self.id.with(FRAGMENT)));
        let strangers = self.strangers.get_or_insert_default();
        strangers.seek = sought.as_deref().and_then(fragment);
        if let Some(href) = sought {
            ui.ctx()
                .data_mut(|data| data.insert_temp(Id::new(FRAGMENT), href));
        }
        let read = read(ui.ctx(), body, self.line_breaks);
        match read.get() {
            Some(blocks) => {
                self.show_blocks(ui, blocks, width);
            }
            None => {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, BODY_LINE), Sense::hover());
                let muted = theme::muted_foreground();
                widgets::text_in(ui, rect, "Reading…", font(14.0, Weight::Regular), muted);
            }
        }
    }
}

struct Read {
    blocks: Arc<OnceLock<Vec<Block>>>,
    bytes: usize,
    /// The frame that last drew it.
    used: u64,
}

/// The blocks of `body`, read once while it stays on screen; empty while a long one is read.
fn read(ctx: &egui::Context, body: &Body, line_breaks: bool) -> Arc<OnceLock<Vec<Block>>> {
    thread_local! {
        static READ: RefCell<HashMap<(u64, bool), Read>> = RefCell::default();
    }
    let key = (body.key(), line_breaks);
    let frame = ctx.cumulative_frame_nr();
    let known = READ.with_borrow_mut(|cache| {
        let read = cache.get_mut(&key)?;
        read.used = frame;
        Some(read.blocks.clone())
    });
    if let Some(blocks) = known {
        return blocks;
    }
    let blocks = Arc::new(OnceLock::new());
    let fill = {
        let (blocks, text) = (blocks.clone(), body.text().clone());
        move || {
            READING.set(true);
            let read = tame(parse_with(&text, line_breaks));
            READING.set(false);
            let _ = blocks.set(read);
        }
    };
    let bytes = body.text().len();
    if bytes > LONG {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            fill();
            ctx.request_repaint();
        });
    } else {
        fill();
    }
    READ.with_borrow_mut(|cache| {
        let held: usize = cache.values().map(|read| read.bytes).sum();
        if cache.len() >= KEPT || held + bytes > KEPT_BYTES {
            cache.retain(|_, read| read.used + 1 >= frame);
        }
        let read = Read {
            blocks: blocks.clone(),
            bytes,
            used: frame,
        };
        cache.insert(key, read);
    });
    blocks
}

/// The blocks of a stranger's text as they may be shown, few enough side by side.
fn tame(blocks: Vec<Block>) -> Vec<Block> {
    let blocks = blocks.into_iter().map(|block| match block {
        Block::Paragraph(inlines) => illustrated(inlines, Block::Paragraph),
        Block::Heading(level, inlines) => {
            illustrated(inlines, |words| Block::Heading(level, words))
        }
        Block::List { start, items } => {
            let items: Vec<_> = items.into_iter().map(tame).collect();
            let lists = chunks(items, NEIGHBOURS).into_iter().enumerate();
            let lists = lists.map(|(index, items)| Block::List {
                start: start.map(|first| first.saturating_add((index * NEIGHBOURS) as u64)),
                items,
            });
            together(lists, Some(4.0))
        }
        Block::Code {
            language,
            code,
            meta,
            ..
        } => tame_code(
            &one_line(&language),
            &undrawn::named(&code),
            &one_line(&meta),
        ),
        Block::Table {
            alignments,
            head,
            rows,
        } => tame_table(&alignments, head, rows),
        Block::Quote(blocks) => Block::Quote(tame(blocks)),
        Block::Alert(kind, blocks) => Block::Alert(kind, tame(blocks)),
        Block::Details {
            summary,
            open,
            blocks,
        } => Block::Details {
            summary: short(without_images(summary)),
            open,
            blocks: tame(blocks),
        },
        Block::Footnotes(list) => {
            let list = together(tame(vec![*list]), None);
            Block::Footnotes(Box::new(list))
        }
        Block::Image(picture) => Block::Image(tame_picture(picture)),
        Block::Group { blocks, gap } => together(tame(blocks), gap),
        block @ (Block::Rule | Block::Anchor(_)) => block,
    });
    // A paragraph may refer to 100,000 notes, each of which has the place it goes back to.
    let mut places = 0;
    let blocks = blocks.filter(|block| {
        places = if drawn(block) { 0 } else { places + 1 };
        places <= NEIGHBOURS
    });
    grouped(blocks.collect(), None)
}

fn tame_picture(picture: Picture) -> Picture {
    Picture {
        alt: one_line(&picture.alt),
        link: picture.link.as_deref().and_then(web_address),
        src: picture.src,
    }
}

/// The words of a line and its images, each image alone. The spaces and the line breaks around
/// images are not kept: each starts a line.
fn apart(inlines: Vec<Inline>) -> Vec<Vec<Inline>> {
    let image = |inline: &Inline| matches!(inline, Inline::Image(_));
    if !inlines.iter().any(image) {
        return vec![inlines];
    }
    let blank = |inline: &Inline| match inline {
        Inline::Text(text, _) => text.trim().is_empty(),
        Inline::Break => true,
        _ => false,
    };
    let runs = inlines.chunk_by(|one, next| !image(one) && !image(next));
    let runs = runs.map(|run| {
        let start = run.iter().position(|inline| !blank(inline));
        let end = run.iter().rposition(|inline| !blank(inline));
        let (Some(start), Some(end)) = (start, end) else {
            return Vec::new();
        };
        let mut run = run[start..=end].to_vec();
        if let Some(Inline::Text(first, _)) = run.first_mut() {
            first.drain(..first.len() - first.trim_start().len());
        }
        if let Some(Inline::Text(last, _)) = run.last_mut() {
            last.truncate(last.trim_end().len());
        }
        run
    });
    runs.filter(|run| !run.is_empty()).collect()
}

/// A line, its words as `words` has them, and each of its images on a line of its own after the
/// words before it.
fn illustrated(inlines: Vec<Inline>, words: impl Fn(Vec<Inline>) -> Block) -> Block {
    let runs = apart(inlines).into_iter().map(|run| match &run[..] {
        [Inline::Image(picture)] => Block::Image(tame_picture(picture.clone())),
        _ => together(pieces(run, PIECE).into_iter().map(&words), Some(0.0)),
    });
    together(runs, Some(IMAGE_GAP))
}

/// A line that has no room for images: what they are called stands for them.
fn without_images(inlines: Vec<Inline>) -> Vec<Inline> {
    let words = inlines.into_iter().map(|inline| match inline {
        Inline::Image(picture) => {
            let alt = match picture.alt.trim() {
                "" => "Image",
                alt => alt,
            };
            let style = Style {
                link: picture.link,
                ..Style::default()
            };
            Inline::Text(alt.to_owned(), style)
        }
        other => other,
    });
    words.collect()
}

/// Blocks as one, `gap` apart.
fn together(blocks: impl IntoIterator<Item = Block>, gap: Option<f32>) -> Block {
    let mut blocks: Vec<Block> = blocks.into_iter().collect();
    match blocks.len() {
        1 => blocks.remove(0),
        _ => Block::Group {
            blocks: grouped(blocks, gap),
            gap,
        },
    }
}

/// Blocks in groups of groups, so that no more than `NEIGHBOURS` stand side by side. An anchor
/// stays with the block it is the place of.
fn grouped(mut blocks: Vec<Block>, gap: Option<f32>) -> Vec<Block> {
    while blocks.iter().filter(|block| drawn(block)).count() > NEIGHBOURS {
        let mut groups = Vec::new();
        let mut group = Vec::new();
        let mut beside = 0;
        for block in blocks {
            if beside == NEIGHBOURS {
                let blocks = std::mem::take(&mut group);
                groups.push(Block::Group { blocks, gap });
                beside = 0;
            }
            beside += usize::from(drawn(&block));
            group.push(block);
        }
        groups.push(Block::Group { blocks: group, gap });
        blocks = groups;
    }
    blocks
}

fn drawn(block: &Block) -> bool {
    !matches!(block, Block::Anchor(_))
}

fn chunks<T>(items: Vec<T>, size: usize) -> Vec<Vec<T>> {
    let mut chunks = Vec::with_capacity(items.len().div_ceil(size));
    let mut items = items.into_iter();
    loop {
        let chunk: Vec<T> = items.by_ref().take(size).collect();
        if chunk.is_empty() {
            return chunks;
        }
        chunks.push(chunk);
    }
}

/// Where `text` is cut to hold `room` characters: after a space when one is near.
fn cut(text: &str, room: usize) -> usize {
    if text.len() <= room {
        return text.len();
    }
    let Some((end, _)) = text.char_indices().nth(room) else {
        return text.len();
    };
    let space = text[..end].rmatch_indices(char::is_whitespace).next();
    space
        .map(|(at, space)| at + space.len())
        .filter(|at| end - at < 200)
        .unwrap_or(end)
}

/// What a stranger's line may show and do, in pieces of `room` characters at most. Each starts a
/// line: they are cut at one of the text's own when they can be.
fn pieces(inlines: Vec<Inline>, room: usize) -> Vec<Vec<Inline>> {
    let mut pieces = vec![Vec::new()];
    let mut left = room;
    let mut put = |inline: Inline| {
        let (mut text, style) = match inline {
            Inline::Break => {
                let piece = pieces.last_mut().expect("there is always one");
                if left < room / 4 || piece.len() > RUNS * 3 / 4 {
                    pieces.push(Vec::new());
                    left = room;
                } else {
                    piece.push(Inline::Break);
                }
                return;
            }
            Inline::Text(text, style) => (text, Some(style)),
            Inline::Code(text) => (text, None),
            Inline::Image(_) => {
                let piece = pieces.last_mut().expect("there is always one");
                piece.push(inline);
                return;
            }
            // `code_inline` and `link_chip` make no chip of a stranger's text.
            chip => (super::plain(&[chip]), Some(Style::default())),
        };
        loop {
            if left == 0 || pieces.last().is_some_and(|piece| piece.len() >= RUNS) {
                pieces.push(Vec::new());
                left = room;
            }
            let rest = text.split_off(cut(&text, left));
            left -= text.chars().count().min(left);
            let piece = pieces.last_mut().expect("there is always one");
            piece.push(match &style {
                Some(style) => Inline::Text(text, style.clone()),
                None => Inline::Code(text),
            });
            if rest.is_empty() {
                return;
            }
            text = rest;
            left = 0;
        }
    };
    for inline in inlines {
        match inline {
            Inline::Text(text, mut style) => {
                style.link = style.link.as_deref().and_then(web_address);
                for (part, named) in undrawn::parts(&text) {
                    let style = Style {
                        named,
                        ..style.clone()
                    };
                    put(Inline::Text(part.into_owned(), style));
                }
            }
            Inline::Code(code) => put(Inline::Code(undrawn::named(&code))),
            other => put(other),
        }
    }
    pieces
}

/// The first piece of a text that is given one place, such as a cell.
fn short(inlines: Vec<Inline>) -> Vec<Inline> {
    let inlines = apart(inlines).into_iter().flatten();
    let inlines = inlines.map(|inline| match inline {
        Inline::Image(picture) => Inline::Image(tame_picture(picture)),
        other => other,
    });
    let mut pieces = pieces(inlines.collect(), CELL).into_iter();
    let mut first = pieces.next().unwrap_or_default();
    let mut images = first.iter().enumerate();
    let past = images
        .by_ref()
        .filter(|(_, inline)| matches!(inline, Inline::Image(_)))
        .nth(IMAGES)
        .map(|(place, _)| place);
    if let Some(place) = past {
        first.truncate(place);
    }
    if past.is_some() || pieces.next().is_some() {
        first.push(Inline::Text("…".into(), Style::default()));
    }
    first
}

/// The address a link opens, as it will be opened: its host in ASCII, so that a letter of another
/// script does not pass for the one it looks like. `None` for what is not on the web.
fn web_address(href: &str) -> Option<String> {
    const LONGEST: usize = 4_096;
    if href.len() > LONGEST {
        return None;
    }
    if href.starts_with('#') {
        return Some(href.to_owned());
    }
    let url = match href.strip_prefix("//") {
        Some(rest) => Url::parse(&format!("https://{rest}")),
        None => Url::parse(href),
    };
    let url = url.ok()?;
    let opens = matches!(url.scheme(), "http" | "https") && url.has_host();
    let address = String::from(url);
    ((opens || address.starts_with("mailto:")) && address.len() <= LONGEST).then_some(address)
}

fn tame_code(language: &str, code: &str, meta: &str) -> Block {
    let mut parts = Vec::new();
    let mut rest = code;
    while !rest.is_empty() {
        let window = &rest[..rest
            .char_indices()
            .nth(CODE)
            .map_or(rest.len(), |(at, _)| at)];
        let whole = window.len() == rest.len();
        let mut lines = window.match_indices('\n').map(|(at, _)| at);
        let end = match lines.clone().nth(LINES - 1) {
            Some(end) => end,
            None if whole => rest.len(),
            // A line that is longer still is cut anywhere.
            None => lines
                .next_back()
                .filter(|at| *at > 0)
                .unwrap_or(window.len()),
        };
        parts.push(&rest[..end]);
        rest = &rest[end..];
        rest = rest.strip_prefix('\n').unwrap_or(rest);
    }
    let block = |code: &str, part| Block::Code {
        language: language.to_owned(),
        code: code.to_owned(),
        meta: meta.to_owned(),
        part,
    };
    if parts.len() < 2 {
        return block(code, None);
    }
    let whole: Arc<str> = code.into();
    let last = parts.len() - 1;
    let parts = parts.into_iter().enumerate().map(|(index, code)| {
        let part = CodePart {
            first: index == 0,
            last: index == last,
            whole: whole.clone(),
        };
        block(code, Some(part))
    });
    together(parts, Some(0.0))
}

type Row = Vec<Vec<Inline>>;

/// A long or wide table as several, each under the head of its columns.
fn tame_table(alignments: &[pulldown_cmark::Alignment], head: Row, rows: Vec<Row>) -> Block {
    let cells = |row: Row| -> Row { row.into_iter().map(short).collect() };
    let head = cells(head);
    let rows: Vec<Row> = rows.into_iter().map(cells).collect();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(head.len());
    if columns <= COLUMNS && rows.len() <= ROWS {
        return Block::Table {
            alignments: alignments.to_vec(),
            head,
            rows,
        };
    }
    let mut tables = Vec::new();
    let mut rows = rows.chunks(ROWS);
    loop {
        // One without rows still shows its head.
        let rows = rows
            .next()
            .filter(|rows| !rows.is_empty() || tables.is_empty());
        if rows.is_none() && !tables.is_empty() {
            break;
        }
        let rows = rows.unwrap_or_default();
        for from in (0..columns).step_by(COLUMNS) {
            let part =
                |row: &Row| -> Row { row.iter().skip(from).take(COLUMNS).cloned().collect() };
            let alignments = alignments.iter().skip(from).take(COLUMNS);
            tables.push(Block::Table {
                alignments: alignments.copied().collect(),
                head: part(&head),
                rows: rows.iter().map(part).collect(),
            });
        }
    }
    together(tables, None)
}

/// What is thought of `block` while it was never drawn.
pub(super) fn guess(block: &Block, width: f32, images: Option<&Images>) -> Guess {
    Guess {
        height: estimate(block, width, images),
        stops: stops(block, images),
    }
}

/// Whether the keyboard stops anywhere in `block`: at a link, an image, or a button.
fn stops(block: &Block, images: Option<&Images>) -> bool {
    let line = |inlines: &[Inline]| {
        let link =
            |inline: &Inline| matches!(inline, Inline::Text(_, style) if style.link.is_some());
        inlines.iter().any(link)
    };
    let any = |blocks: &[Block]| blocks.iter().any(|block| stops(block, images));
    match block {
        Block::Paragraph(words) | Block::Heading(_, words) => line(words),
        Block::List { items, .. } => items.iter().any(|item| any(item)),
        // Its buttons are over its first lines.
        Block::Code { part, .. } => part.as_ref().is_none_or(|part| part.first),
        Block::Table { .. } | Block::Details { .. } => true,
        Block::Quote(blocks) | Block::Alert(_, blocks) | Block::Group { blocks, .. } => any(blocks),
        Block::Footnotes(list) => stops(list, images),
        Block::Image(picture) => {
            picture.link.is_some() || address_of(images, &picture.src).is_some()
        }
        Block::Rule | Block::Anchor(_) => false,
    }
}

/// About how high `block` is.
fn estimate(block: &Block, width: f32, images: Option<&Images>) -> f32 {
    /// The width of a character of the text, about.
    const CHARACTER: f32 = 7.0;
    let text = |length: usize, line: f32, width: f32| {
        let row = (width / CHARACTER).max(1.0);
        (length as f32 / row).ceil().max(1.0) * line
    };
    let inlines = |inlines: &[Inline], line: f32| {
        let mut length = 0;
        let mut breaks = 0;
        for inline in inlines {
            match inline {
                Inline::Text(text, _) | Inline::Code(text) => length += text.len(),
                _ => breaks += 1,
            }
        }
        text(length, line, width) + breaks as f32 * line
    };
    let column = |blocks: &[Block], gap: Option<f32>, width: f32| -> f32 {
        let blocks = blocks.iter().filter(|block| drawn(block));
        let blocks = blocks.map(|block| estimate(block, width, images));
        let gap = gap.unwrap_or(super::BLOCK_MARGIN);
        (blocks.map(|height| height + gap).sum::<f32>() - gap).max(0.0)
    };
    match block {
        Block::Paragraph(line) => inlines(line, BODY_LINE),
        Block::Heading(_, line) => inlines(line, 28.0),
        Block::List { items, .. } => {
            let items = items.iter().map(|item| column(item, None, width - 20.0));
            items.map(|height| height + 4.0).sum()
        }
        Block::Code { code, part, .. } => {
            let lines = code
                .split('\n')
                .map(|line| text(line.len(), 18.0, width - 30.0));
            let (first, last) = part
                .as_ref()
                .map_or((true, true), |part| (part.first, part.last));
            let frame = if first { 44.0 } else { 0.0 } + if last { 14.0 } else { 0.0 };
            lines.sum::<f32>() + frame
        }
        Block::Table { rows, .. } => {
            let illustrated = |inline: &&Inline| matches!(inline, Inline::Image(_));
            let rows = rows.iter().map(|row| {
                let cells = row
                    .iter()
                    .map(|cell| cell.iter().filter(illustrated).count());
                cells.max().unwrap_or(0) as f32 * (CHIP + IMAGE_GAP) + 35.0
            });
            rows.sum::<f32>() + 35.0 + 26.0
        }
        Block::Quote(blocks) => column(blocks, None, width - 15.0),
        Block::Alert(_, blocks) => 30.0 + column(blocks, None, width - 15.0),
        Block::Details { open, blocks, .. } => match open {
            true => 40.0 + column(blocks, None, width - 30.0),
            false => 40.0,
        },
        Block::Footnotes(list) => 13.0 + estimate(list, width, images),
        Block::Group { blocks, gap } => column(blocks, *gap, width),
        Block::Rule => 1.0,
        Block::Anchor(_) => 0.0,
        Block::Image(picture) => {
            let address = address_of(images, &picture.src);
            match address.filter(|url| images.is_some_and(|images| images.own(url))) {
                Some(address) => fitted(image_size(&format!("md-direct:{address}")), width).y,
                None => CHIP,
            }
        }
    }
}

/// Where a link leads: its host, or what stands for one, and its address in full.
fn destination(address: &str) -> (String, String) {
    let host = Url::parse(address).ok().and_then(|url| {
        let host = url.host_str()?;
        Some(match url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        })
    });
    let what = match address.starts_with('#') {
        true => "In this text",
        false => "Mail",
    };
    (host.unwrap_or_else(|| what.to_owned()), one_line(address))
}

/// Has `response`, called `label`, lead to `address`: it says where as soon as it is pointed at or
/// has the focus. The address when it is to be opened; one in the text itself is gone to at once.
pub(super) fn lead(ui: &Ui, response: &Response, label: &str, address: &str) -> Option<String> {
    let (host, whole) = destination(address);
    response.widget_info(|| {
        let label = format!("{label} ({host})");
        egui::WidgetInfo::labeled(egui::WidgetType::Link, ui.is_enabled(), label)
    });
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.hovered() || response.has_focus() {
        egui::Tooltip::for_widget(response).show(|ui| {
            ui.set_max_width(420.0);
            let (text, muted) = (theme::foreground(), theme::muted_foreground());
            ui.label(
                egui::RichText::new(&host)
                    .font(font(12.0, Weight::Medium))
                    .color(text),
            );
            if whole != host {
                let whole = egui::RichText::new(&whole);
                ui.label(whole.font(theme::mono(11.0)).color(muted));
            }
        });
    }
    if response.secondary_clicked()
        && let Some(at) = response.interact_pointer_pos()
    {
        let link = (!address.starts_with('#')).then(|| address.to_owned());
        ui.ctx().data_mut(|data| {
            data.insert_temp(Id::new(widgets::TEXT_MENU_REQUEST), (at, link));
        });
    }
    if !response.clicked() {
        return None;
    }
    if address.starts_with('#') {
        ui.ctx()
            .data_mut(|data| data.insert_temp(Id::new(FRAGMENT), address.to_owned()));
        return None;
    }
    Some(address.to_owned())
}

struct Link<'i> {
    address: &'i str,
    label: String,
    /// Its place in each row it is in.
    places: Vec<Rect>,
}

/// The links of a text laid at `pos`. They are widgets of their own, for the keyboard and for a
/// screen reader, and each says where it leads as soon as it is pointed at or has the focus.
/// Returns the address of the one that was clicked.
pub(super) fn links(
    ui: &Ui,
    pos: Pos2,
    inlines: &Inlines,
    sections: &[usize],
    id: Id,
) -> Option<String> {
    let mut links: Vec<Link> = Vec::new();
    // Whether the character before belongs to the last of them, on the same row or not.
    let mut follows = false;
    let mut index = 0;
    for placed in &inlines.galley.rows {
        let row = Rect::from_min_size(pos + placed.pos.to_vec2(), placed.row.size);
        let mut started = false;
        for glyph in &placed.row.glyphs {
            let section = sections.get(index);
            index += 1;
            let link = section.and_then(|section| inlines.links.get(*section)?.as_deref());
            let Some(address) = link else {
                follows = false;
                continue;
            };
            let left = row.left() + glyph.pos.x;
            let place = Rect::from_x_y_ranges(left..=left + glyph.advance_width, row.y_range());
            follows &= links.last().is_some_and(|link| link.address == address);
            if !follows {
                links.push(Link {
                    address,
                    label: String::new(),
                    places: Vec::new(),
                });
                started = false;
            }
            follows = true;
            let link = links.last_mut()?;
            link.label.push(glyph.chr);
            match link.places.last_mut() {
                Some(last) if started => *last |= place,
                _ => link.places.push(place),
            }
            started = true;
        }
        index += usize::from(placed.ends_with_newline);
    }
    let mut opened = None;
    for (index, link) in links.iter().enumerate() {
        let id = id.with(("link", index));
        let mut whole: Option<Response> = None;
        for (row, place) in link.places.iter().enumerate() {
            // The keyboard stops once at a link, however many rows it takes.
            let sense = if row == 0 {
                Sense::click()
            } else {
                Sense::CLICK
            };
            let response = ui.interact(*place, id.with(row), sense);
            whole = Some(match whole {
                Some(whole) => whole | response,
                None => response,
            });
        }
        let Some(response) = whole else { continue };
        if response.hovered() || response.has_focus() {
            let line = Stroke::new(1.0, super::INFO_FOREGROUND);
            for place in &link.places {
                ui.painter()
                    .hline(place.x_range(), place.bottom() - 4.0, line);
                show_focus(ui, &response, *place, 4);
            }
        }
        opened = lead(ui, &response, link.label.trim(), link.address).or(opened);
    }
    opened
}

#[cfg(test)]
mod tests;
