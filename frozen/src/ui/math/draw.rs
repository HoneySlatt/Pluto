//! A formula among the words of a text: the room it takes in its line, and its drawing there.
//!
//! In the text's galley a formula is its LaTeX, invisible and without width, then an empty character
//! as wide as the formula. So a copy, a search, a citation, "Select All" and a screen reader find the
//! LaTeX where they find words, and the line wraps before or after the formula, never within it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontId, Galley, Pos2, Rect, Sense, Ui, UiBuilder, Vec2, text::TextFormat,
};

use super::raster::Extent;
use super::store::{Key, Settled, State, Store};
use super::typeset::{Size, Typeset};
use super::{Formula, Owner};
use crate::theme;

/// KaTeX's own size beside the text around it (T3's `font-size: 1.21em`).
const SIZE: f32 = 1.21;
/// T3's `px-0.5` beside a formula on a line of its own. It puts `px-[0.25em]` beside one among the
/// words, where its scroll area would cut what leans out of the box; nothing cuts it here, and a full
/// stop stands against its formula.
const DISPLAY_PAD: f32 = 2.0;
/// T3's `py-0.75`, for what reaches out of the formula's box.
const PAD_Y: f32 = 3.0;
/// The scroll bar under a formula wider than its text.
const SCROLL_BAR: f32 = 8.0;
/// The size of the invisible LaTeX: 5,000 characters of it are narrower than a pixel.
const UNSEEN: f32 = 0.0001;
/// What holds a formula's room: a character without width, ink or place to wrap, which the client's
/// texts already use for their layout alone (`md_copy`, `citations`).
const JOINER: char = '\u{200b}';

/// A formula in a text being laid out.
#[derive(Clone, Debug)]
pub(crate) struct Unit {
    key: Key,
    size: Size,
    /// Points in one em of the formula.
    em: f32,
    /// The width it takes in its line; it scrolls when it is wider itself.
    width: f32,
    pad: f32,
    /// On a line of its own, centred.
    pub(crate) alone: bool,
    color: Color32,
    /// Where the character that holds its place is, in bytes of the galley's text.
    at: usize,
}

/// Where the unit of this number stands in a galley: its left edge and its baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub(super) unit: usize,
    pub(super) left: f32,
    pub(super) baseline: f32,
}

/// How a formula shows.
pub(crate) enum Look {
    Typeset(Unit),
    /// Its LaTeX, among the words: it waits to be typeset, or has no room.
    Text,
    /// Its LaTeX as code, and what refuses it.
    Refused(Arc<str>),
}

/// How `formula` shows in a text of `size` that wraps at `wrap`; `one_line` when nothing in it takes a
/// line of its own.
pub(crate) fn look(
    ctx: &egui::Context,
    owner: Owner,
    formula: &Arc<Formula>,
    (size, color): (f32, Color32),
    (wrap, one_line): (f32, bool),
) -> Look {
    let store = ctx.plugin_or_default::<Store>();
    let state = store.lock().state(ctx, owner, formula);
    let room = match state {
        State::Ready(size) => size,
        State::Waiting => return Look::Text,
        State::Refused(reason) => return Look::Refused(reason),
    };
    let alone = formula.display && !one_line;
    let mut unit = Unit {
        key: (owner, formula.clone()),
        size: room,
        em: size * SIZE,
        width: 0.0,
        pad: if alone { DISPLAY_PAD } else { 0.0 },
        alone,
        color,
        at: 0,
    };
    // A hair under the line's width, which the text's own arithmetic may round; less than what
    // makes a formula scroll, for a table's cell is just as wide as its formula.
    let most = (wrap - 0.25).max(1.0);
    unit.width = match alone && wrap.is_finite() {
        true => most,
        false => unit.natural().min(most),
    };
    Look::Typeset(unit)
}

impl Unit {
    fn natural(&self) -> f32 {
        self.size.width * self.em + 2.0 * self.pad
    }

    fn scrolls(&self) -> bool {
        self.natural() > self.width + 0.5
    }

    /// The room above and below the baseline.
    fn room(&self) -> (f32, f32) {
        let margin = if self.alone { self.em } else { 0.0 };
        let bar = if self.scrolls() { SCROLL_BAR } else { 0.0 };
        (
            self.size.height * self.em + PAD_Y + margin,
            self.size.depth * self.em + PAD_Y + margin + bar,
        )
    }

    /// What stands for the formula in a text that is `before` bytes long so far, in the `format` of
    /// the words around it: each its own section, and in this order.
    pub(crate) fn sections(
        &mut self,
        before: usize,
        format: TextFormat,
    ) -> [(String, TextFormat); 3] {
        // A space in the LaTeX is no place to wrap.
        let tex = self.key.1.line().replace(' ', "\u{a0}");
        self.at = before + tex.len() + JOINER.len_utf8();
        let joint = TextFormat {
            color: Color32::TRANSPARENT,
            ..format
        };
        let unseen = TextFormat {
            font_id: FontId::monospace(UNSEEN),
            ..joint.clone()
        };
        // The room goes before a character, and is lost to the one that opens a line: the joiner
        // between them keeps that from it.
        let place = TextFormat {
            extra_letter_spacing: self.width,
            ..joint.clone()
        };
        [
            (tex, unseen),
            (JOINER.into(), joint),
            (JOINER.into(), place),
        ]
    }
}

/// Copied text without what holds the formulas' room: the two joiners after the delimiter that closes
/// one, or what is left of them where the copy starts among them. Any other is the text's own, or
/// marks a line break of the layout, which `widgets::CopyCleanup` removes with it.
pub(super) fn without_joiners(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // How many of the joiners that come may hold a room.
    let mut held = 2;
    let mut last = ' ';
    for (at, c) in text.char_indices() {
        let marks_break = out.is_empty() && text[at..].starts_with("\u{200b}\n");
        if c == JOINER && held > 0 && !marks_break {
            held -= 1;
            continue;
        }
        held = match (last, c) {
            ('\\', ')' | ']') => 2,
            _ => 0,
        };
        last = c;
        out.push(c);
    }
    out
}

/// `galley` with rows tall enough for `units`, and where each stands. `line` is the height of a row of
/// words, whose place around the baseline it keeps, as a line of CSS does.
///
/// The galley of a text is the same one in every frame, and so is its answer, kept while it is asked.
pub(crate) fn settle(
    ctx: &egui::Context,
    galley: Arc<Galley>,
    units: &[Unit],
    line: f32,
) -> (Arc<Galley>, Arc<[Place]>) {
    if units.is_empty() {
        return (galley, Arc::default());
    }
    let store = ctx.plugin_or_default::<Store>();
    let mut store = store.lock();
    let pass = store.pass;
    let settled = store
        .settled
        .entry(Arc::as_ptr(&galley) as usize)
        .or_insert_with(|| {
            let (settled, places) = settle_uncached(&galley, units, line);
            Settled {
                _input: galley,
                galley: Arc::new(settled),
                places: places.into(),
                used: pass,
            }
        });
    settled.used = pass;
    (settled.galley.clone(), settled.places.clone())
}

fn settle_uncached(galley: &Arc<Galley>, units: &[Unit], line: f32) -> (Galley, Vec<Place>) {
    let mut galley = Galley::clone(galley);
    let mut places: Vec<Place> = Vec::with_capacity(units.len());
    // A row has a glyph for each character of the text, but for the line break that ends it.
    let mut characters = galley.job.text.char_indices();
    let mut next = units.iter().enumerate().peekable();
    let mut top = 0.0f32;
    let mut bounds = Rect::NOTHING;
    for placed in &mut galley.rows {
        let first = places.len();
        for glyph in &placed.row.glyphs {
            let at = characters.next().map(|(at, _)| at);
            if let Some((unit, held)) = next.next_if(|(_, unit)| Some(unit.at) == at)
                // A line cut short ends with an ellipsis in its place.
                && glyph.chr == JOINER
            {
                places.push(Place {
                    unit,
                    left: placed.pos.x + glyph.pos.x - held.width,
                    baseline: 0.0,
                });
            }
        }
        if placed.ends_with_newline {
            characters.next();
        }
        let here = &mut places[first..];
        // That of the tallest font, by which `widgets::center_rows` places the others.
        let glyphs = placed.row.glyphs.iter();
        let strut = glyphs.max_by(|a, b| a.font_height.total_cmp(&b.font_height));
        let mut baseline = strut.map_or(0.0, |glyph| glyph.pos.y);
        let words = (baseline, placed.row.size.y - baseline);
        let alone = here.first().is_some_and(|place| units[place.unit].alone);
        let (above, below) = here
            .iter()
            .map(|place| units[place.unit].room())
            .fold(if alone { (0.0, 0.0) } else { words }, |most, room| {
                (most.0.max(room.0), most.1.max(room.1))
            });
        placed.pos.y = top.round();
        if (above, below) == words {
            top += line;
        } else {
            let (above, below) = (above.ceil(), below.ceil());
            top += above + below;
            let down = above - baseline;
            let row = Arc::make_mut(&mut placed.row);
            row.size.y = above + below;
            for glyph in &mut row.glyphs {
                glyph.pos.y += down;
            }
            for vertex in &mut row.visuals.mesh.vertices {
                vertex.pos.y += down;
            }
            row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(Vec2::new(0.0, down));
            baseline = above;
        }
        for place in here {
            place.baseline = placed.pos.y + baseline;
        }
        bounds |= placed
            .row
            .visuals
            .mesh_bounds
            .translate(placed.pos.to_vec2());
    }
    galley.rect.max.y = galley.rect.min.y + top;
    galley.mesh_bounds = bounds;
    (galley, places)
}

/// Draws the formulas of a galley that is at `pos`.
pub(crate) fn paint(ui: &mut Ui, pos: Pos2, units: &[Unit], places: &[Place], id: egui::Id) {
    for place in places {
        let unit = &units[place.unit];
        // A fault costs the formula it is in, never the client. Its room is painted again as LaTeX,
        // and egui drops what a panic left half done with the child it was in.
        let painted = catch_unwind(AssertUnwindSafe(|| {
            paint_unit(ui, pos, unit, place, id.with(("formula", place.unit)));
        }));
        if painted.is_err() {
            let store = ui.ctx().plugin_or_default::<Store>();
            store.lock().refuse(ui.ctx(), &unit.key);
        }
    }
}

fn paint_unit(ui: &mut Ui, pos: Pos2, unit: &Unit, place: &Place, id: egui::Id) {
    let (above, below) = unit.room();
    let margin = if unit.alone { unit.em } else { 0.0 };
    let baseline = pos.y + place.baseline;
    let left = pos.x + place.left;
    let rect = Rect::from_min_max(
        Pos2::new(left, baseline - above + margin),
        Pos2::new(left + unit.width, baseline + below - margin),
    );
    if !ui.is_rect_visible(rect) {
        return;
    }
    let store = ui.ctx().plugin_or_default::<Store>();
    let list = store.lock().list(ui.ctx(), &unit.key);
    let Some(typeset) = list else {
        write(ui, rect, unit);
        return;
    };
    let natural = unit.natural();
    if !unit.scrolls() {
        let left = rect.left() + (unit.width - natural) / 2.0;
        draw(ui, Pos2::new(left + unit.pad, baseline), unit, &typeset);
        return;
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    egui::ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink(false)
        .show(&mut child, |ui| {
            let size = Vec2::new(natural, rect.height());
            let (inside, _) = ui.allocate_exact_size(size, Sense::hover());
            let at = Pos2::new(inside.left() + unit.pad, baseline);
            draw(ui, at, unit, &typeset);
        });
}

/// Writes as much of a formula's LaTeX as its room shows, while nothing draws it.
fn write(ui: &Ui, room: Rect, unit: &Unit) {
    let font = theme::mono(12.0);
    let step = ui.fonts_mut(|fonts| fonts.glyph_width(&font, ' ')).max(1.0);
    let shown = (room.width() / step) as usize + 1;
    let tex: String = unit.key.1.line().chars().take(shown).collect();
    let galley = ui.painter().layout_no_wrap(tex, font, unit.color);
    let at = Pos2::new(room.left(), room.center().y - galley.size().y / 2.0);
    let sight = room.intersect(ui.clip_rect());
    ui.painter()
        .with_clip_rect(sight)
        .galley(at.round(), galley, unit.color);
}

/// Draws a formula whose baseline starts at `at`: the tiles in sight, on whole pixels.
fn draw(ui: &Ui, at: Pos2, unit: &Unit, typeset: &Arc<Typeset>) {
    let scale = ui.pixels_per_point();
    let extent = Extent::new(typeset, unit.em * scale);
    let (left, baseline) = ((at.x * scale).round(), (at.y * scale).round());
    let sight = ui.clip_rect();
    let along = |from: f32, to: f32, start: f32| {
        let count = |edge: f32| (edge * scale - start).clamp(-1e6, 1e6) as i32;
        count(from) - 1..count(to) + 1
    };
    let x = along(sight.left(), sight.right(), left);
    let y = along(sight.top(), sight.bottom(), baseline);
    // Where nothing has a colour of its own, white pixels serve for every colour of the text.
    let (ink, tint) = match typeset.colored {
        true => (unit.color, Color32::WHITE),
        false => (Color32::WHITE, unit.color),
    };
    let store = ui.ctx().plugin_or_default::<Store>();
    let mut store = store.lock();
    for tile in extent.tiles(x, y) {
        let texture = store.tile(ui.ctx(), &unit.key, typeset, &extent, tile, ink);
        // Its pixels come in the next frames.
        let Some(texture) = texture else {
            continue;
        };
        let [x, y, width, height] = extent.tile(tile).map(|pixels| pixels as f32);
        let corner = Pos2::new((left + x) / scale, (baseline + y) / scale);
        let rect = Rect::from_min_size(corner, Vec2::new(width, height) / scale);
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.painter().image(texture, rect, whole, tint);
    }
}
