//! A formula's pixels, at the exact scale of the screen, in tiles: only those in sight are drawn.
//!
//! Neither of egui's own ways serves. Its font atlas would be built again with twenty more families,
//! for every text and for clients that never show mathematics; its shapes fill no letter with a hole
//! in it. `tiny-skia`, which already draws the client's icons and diagrams, does both.

use std::ops::Range;
use std::time::Instant;

use eframe::egui::{Color32, ColorImage};
use ratex_types::{Color, DisplayItem, PathCommand};
use resvg::tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};

use super::typeset::{TEXT_COLOR, Typeset, glyph};

/// A tile's side, in pixels.
pub(super) const TILE: i32 = 1_024;
/// The thickness of the paths RaTeX strokes without giving one (`\cancel`, `\circled`), in em: that
/// of KaTeX's rules.
const STROKE: f32 = 0.04;
/// What may reach out of a formula's box: a slanted letter, an accent, in em.
const MARGIN: f32 = 0.25;

/// Where a formula's pixels are, around the point where its baseline starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Extent {
    /// Pixels in one em.
    pub(super) em: f32,
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) width: i32,
    pub(super) height: i32,
}

impl Extent {
    /// None of its sides is negative, whatever the formula: `Typeset` promises it.
    pub(super) fn new(typeset: &Typeset, em: f32) -> Self {
        let pixels = |em_count: f64| (em_count as f32 * em).ceil() as i32;
        let margin = (MARGIN * em).ceil() as i32;
        let above = pixels(typeset.list.height) + margin;
        Self {
            em,
            left: -margin,
            top: -above,
            width: pixels(typeset.list.width) + 2 * margin,
            height: above + pixels(typeset.list.depth) + margin,
        }
    }

    /// The tiles that hold some of the pixels `x` and `y`, counted from the baseline's start.
    pub(super) fn tiles(&self, x: Range<i32>, y: Range<i32>) -> impl Iterator<Item = (i32, i32)> {
        let along = |wanted: Range<i32>, from: i32, size: i32| {
            let first = (wanted.start - from).clamp(0, size) / TILE;
            let end = (wanted.end - from).clamp(0, size);
            first..(end + TILE - 1) / TILE
        };
        let columns = along(x, self.left, self.width);
        along(y, self.top, self.height).flat_map(move |row| columns.clone().map(move |c| (c, row)))
    }

    /// Where a tile is, from the baseline's start: its left, its top and its size.
    pub(super) fn tile(&self, (column, row): (i32, i32)) -> [i32; 4] {
        let (x, y) = (column * TILE, row * TILE);
        let size = |whole: i32, from: i32| (whole - from).clamp(1, TILE);
        [
            self.left + x,
            self.top + y,
            size(self.width, x),
            size(self.height, y),
        ]
    }
}

/// The pixels of one tile. What has the text's colour takes `ink`: white, for the painter to tint,
/// where nothing has a colour of its own. None when they are not there by `until`, looked at before
/// each piece: none takes more than about a millisecond.
pub(super) fn draw(
    typeset: &Typeset,
    extent: &Extent,
    tile: (i32, i32),
    ink: Color32,
    until: Option<Instant>,
) -> Option<ColorImage> {
    let [left, top, width, height] = extent.tile(tile);
    let size = [width as usize, height as usize];
    let Some(mut pixmap) = Pixmap::new(width as u32, height as u32) else {
        return Some(ColorImage::filled(size, Color32::TRANSPARENT));
    };
    let em = extent.em;
    // RaTeX counts from the top left corner of the formula's box: here, pixels of the tile. The
    // baseline falls on a whole pixel, like the text's.
    let baseline = typeset.list.height as f32 * em + top as f32;
    let x = |value: f64| value as f32 * em - left as f32;
    let y = |value: f64| value as f32 * em - baseline;
    let mut canvas = Canvas {
        reach: [-em, -em, width as f32 + em, height as f32 + em],
        pixmap: &mut pixmap,
        ink,
    };
    for item in &typeset.list.items {
        if until.is_some_and(|until| Instant::now() >= until) {
            return None;
        }
        match item {
            DisplayItem::GlyphPath {
                x: at,
                y: base,
                scale,
                font,
                char_code,
                color,
            } => {
                let size = *scale as f32 * em;
                let (at, base) = (x(*at), y(*base));
                // No glyph of these fonts reaches further than four times its size.
                let around = [
                    at - size,
                    base - 4.0 * size,
                    at + 4.0 * size,
                    base + 4.0 * size,
                ];
                if canvas.sees(around)
                    && let Some(path) = outline(font, *char_code, size)
                {
                    canvas.fill(&path, Transform::from_translate(at, base), *color);
                }
            }
            DisplayItem::Line {
                x: at,
                y: middle,
                width,
                thickness,
                color,
                dashed,
            } => {
                let thickness = *thickness as f32 * em;
                let (top, bottom) = whole(y(*middle) - thickness / 2.0, thickness);
                let (from, to) = (x(*at), x(*at + *width));
                if *dashed {
                    // CSS's dashes, whose length it leaves open: four thicknesses, then a gap of as much.
                    let step = (bottom - top) * 8.0;
                    let mut at = from + ((canvas.reach[0] - from) / step).floor().max(0.0) * step;
                    while at < to.min(canvas.reach[2]) {
                        canvas.rect([at, top, (at + step / 2.0).min(to), bottom], *color);
                        at += step;
                    }
                } else {
                    canvas.rect([from, top, to, bottom], *color);
                }
            }
            DisplayItem::Rect {
                x: at,
                y: above,
                width,
                height,
                color,
            } => {
                let (left, right) = whole(x(*at), *width as f32 * em);
                let (top, bottom) = whole(y(*above), *height as f32 * em);
                canvas.rect([left, top, right, bottom], *color);
            }
            DisplayItem::Path {
                x: at,
                y: base,
                commands,
                fill,
                color,
            } => {
                let place = Transform::from_row(em, 0.0, 0.0, em, x(*at), y(*base));
                let Some(path) = path(commands).and_then(|path| path.transform(place)) else {
                    continue;
                };
                let bounds = path.bounds();
                if !canvas.sees([bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]) {
                    continue;
                }
                if *fill {
                    canvas.fill(&path, Transform::identity(), *color);
                } else {
                    let stroke = Stroke {
                        width: (STROKE * em).max(1.0),
                        ..Stroke::default()
                    };
                    canvas.stroke(&path, &stroke, *color);
                }
            }
        }
    }
    Some(ColorImage::from_rgba_premultiplied(size, pixmap.data()))
}

/// A rule's edges on whole pixels, one pixel thick at least: half-covered, it looks blurred beside
/// the text.
fn whole(from: f32, thickness: f32) -> (f32, f32) {
    let from = from.round();
    (from, from + thickness.round().max(1.0))
}

struct Canvas<'p> {
    pixmap: &'p mut Pixmap,
    ink: Color32,
    /// The left, top, right and bottom beyond which nothing shows.
    reach: [f32; 4],
}

impl Canvas<'_> {
    fn sees(&self, [left, top, right, bottom]: [f32; 4]) -> bool {
        let [x, y, right_end, bottom_end] = self.reach;
        left < right_end && right > x && top < bottom_end && bottom > y
    }

    fn paint(&self, color: Color) -> Paint<'static> {
        let mut paint = Paint::default();
        if color == TEXT_COLOR {
            let [r, g, b, a] = self.ink.to_srgba_unmultiplied();
            paint.set_color_rgba8(r, g, b, a);
        } else {
            let part = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            paint.set_color_rgba8(part(color.r), part(color.g), part(color.b), part(color.a));
        }
        paint
    }

    fn fill(&mut self, path: &Path, place: Transform, color: Color) {
        let paint = self.paint(color);
        self.pixmap
            .fill_path(path, &paint, FillRule::Winding, place, None);
    }

    fn stroke(&mut self, path: &Path, stroke: &Stroke, color: Color) {
        let paint = self.paint(color);
        self.pixmap
            .stroke_path(path, &paint, stroke, Transform::identity(), None);
    }

    fn rect(&mut self, edges: [f32; 4], color: Color) {
        if !self.sees(edges) {
            return;
        }
        // Cut to what shows: a rule may be longer than what the arithmetic of a fill holds.
        let [x, y, right, bottom] = self.reach;
        let paint = self.paint(color);
        let (mut left, mut right) = (edges[0].max(x), edges[2].min(right));
        // Its ends may fall within a pixel, but `tiny-skia` needs a whole one between them.
        if right - left < 2.0 {
            (left, right) = whole(left, right - left);
        }
        if let Some(rect) = Rect::from_ltrb(left, edges[1].max(y), right, edges[3].min(bottom)) {
            self.pixmap
                .fill_rect(rect, &paint, Transform::identity(), None);
        }
    }
}

fn path(commands: &[PathCommand]) -> Option<Path> {
    let mut path = PathBuilder::new();
    let at = |value: &f64| *value as f32;
    for command in commands {
        match command {
            PathCommand::MoveTo { x, y } => path.move_to(at(x), at(y)),
            PathCommand::LineTo { x, y } => path.line_to(at(x), at(y)),
            PathCommand::QuadTo { x1, y1, x, y } => path.quad_to(at(x1), at(y1), at(x), at(y)),
            PathCommand::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => path.cubic_to(at(x1), at(y1), at(x2), at(y2), at(x), at(y)),
            PathCommand::Close => path.close(),
        }
    }
    path.finish()
}

/// A glyph's outline at `size` pixels to the em, its baseline at 0; none for a space.
fn outline(font: &str, code: u32, size: f32) -> Option<Path> {
    /// Fonts count upwards, pixels downwards.
    struct Pen(PathBuilder);
    impl OutlinePen for Pen {
        fn move_to(&mut self, x: f32, y: f32) {
            self.0.move_to(x, -y);
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.0.line_to(x, -y);
        }
        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            self.0.quad_to(x1, -y1, x, -y);
        }
        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            self.0.cubic_to(x1, -y1, x2, -y2, x, -y);
        }
        fn close(&mut self) {
            self.0.close();
        }
    }
    let (font, glyph) = glyph(font, code)?;
    let mut pen = Pen(PathBuilder::new());
    let settings = DrawSettings::unhinted(Size::new(size), LocationRef::default());
    font.outline_glyphs()
        .get(glyph)?
        .draw(settings, &mut pen)
        .ok()?;
    pen.0.finish()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::Formula;
    use super::super::tests::made_of;
    use super::super::typeset::typeset;
    use super::*;

    fn draw(typeset: &Typeset, extent: &Extent, tile: (i32, i32), ink: Color32) -> ColorImage {
        super::draw(typeset, extent, tile, ink, None).expect("no hurry")
    }

    fn laid(tex: &str) -> Typeset {
        typeset(&Formula {
            tex: tex.into(),
            display: true,
        })
        .unwrap()
    }

    /// How many pixels of `image` in `x` and `y` are more than half covered.
    fn covered(image: &ColorImage, x: Range<usize>, y: Range<usize>) -> usize {
        let dark = |(x, y): &(usize, usize)| image.pixels[y * image.width() + x].a() > 127;
        y.flat_map(|y| x.clone().map(move |x| (x, y)))
            .filter(dark)
            .count()
    }

    #[test]
    fn a_fractions_bar_is_whole_pixels_and_its_letters_stand_on_each_side() {
        let half = laid("\\frac{a}{b}");
        for em in [16.94, 33.88, 25.41] {
            let extent = Extent::new(&half, em);
            let image = draw(&half, &extent, (0, 0), Color32::WHITE);
            assert_eq!(image.size, [extent.width as usize, extent.height as usize]);
            let row = |y: usize| {
                let row = &image.pixels[y * image.width()..][..image.width()];
                let full = row.iter().filter(|p| p.a() == 255).count();
                let some = row.iter().filter(|p| p.a() > 0).count();
                (full, some)
            };
            let bars: Vec<usize> = (0..image.height())
                .filter(|y| row(*y).0 as f32 > em * 0.4)
                .collect();
            let thickness = (0.04 * em).round().max(1.0) as usize;
            assert_eq!(bars.len(), thickness, "at {em}: {bars:?}");
            let (above, below) = (bars[0], bars[bars.len() - 1] + 1);
            assert!(covered(&image, 0..image.width(), 0..above) > 10);
            assert!(covered(&image, 0..image.width(), below..image.height()) > 10);
            // Nothing lies half on a neighbouring pixel.
            assert_eq!(row(above - 1).1, 0);
        }
    }

    #[test]
    fn a_wide_formula_is_drawn_by_tiles_that_meet() {
        let long = laid(&"x+".repeat(200));
        let extent = Extent::new(&long, 34.0);
        assert!(extent.width > 3 * TILE);
        let all: Vec<_> = extent.tiles(-10_000..100_000, -1_000..1_000).collect();
        assert_eq!(all.len() as i32, extent.width.div_euclid(TILE) + 1);
        let seen: Vec<_> = extent.tiles(1_100..1_200, -10..10).collect();
        assert_eq!(seen, [(1, 0)]);
        assert_eq!(extent.tiles(-900..-800, -10..10).count(), 0);
        // A letter cut by a tile's edge goes on in the next, as if drawn whole.
        let across = Extent {
            left: extent.left + TILE - 40,
            width: 80,
            ..extent
        };
        let whole = draw(&long, &across, (0, 0), Color32::WHITE);
        let tiles = [(0, 0), (1, 0)].map(|tile| draw(&long, &extent, tile, Color32::WHITE));
        assert!(covered(&whole, 0..80, 0..whole.height()) > 50);
        for y in 0..whole.height() {
            let row = |image: &ColorImage, x: Range<usize>| {
                let start = y * image.width();
                image.pixels[start + x.start..start + x.end].to_vec()
            };
            let edge = TILE as usize;
            assert_eq!(row(&whole, 0..40), row(&tiles[0], edge - 40..edge));
            assert_eq!(row(&whole, 40..80), row(&tiles[1], 0..40));
        }
        let last = all[all.len() - 1];
        assert_eq!(extent.tile(last)[2], extent.width - last.0 * TILE);
        assert_eq!(extent.tile(last)[0], extent.left + last.0 * TILE);
    }

    /// Whatever is typeset is drawn, at any size, wherever a tile cuts it.
    #[test]
    fn no_formula_stops_what_draws_it() {
        let pieces = [
            "x",
            "y",
            "\\alpha",
            " ",
            "^{",
            "_{",
            "\\frac{x}{",
            "\\sqrt{",
            "\\sqrt[3]{",
            "}",
            "}",
            "\\cancel{",
            "\\xcancel{",
            "\\sout{",
            "\\phase{",
            "\\boxed{",
            "\\overbrace{",
            "\\widehat{",
            "\\vec{",
            "\\xrightarrow{",
            "\\underline{",
            "\\colorbox{red}{",
            "\\textcolor{blue}{",
            "\\raisebox{-3em}{",
            "\\tiny ",
            "\\Huge ",
            "\\kern-9em ",
            "\\kern3.7em ",
            "\\rule{0.01em}{2em}",
            "\\rule{-2em}{1em}",
            "\\rule[-1em]{1.3em}{0em}",
            "\\Biggl(",
            "\\left(x\\right)",
            "\\begin{array}{|c:c|}x&y\\\\\\hdashline z\\end{array}",
            "\\begin{array}{:c}\\hdashline\\end{array}",
            "\\begin{CD}A@>a>>B\\end{CD}",
        ];
        let mut drawn = 0;
        let nothing = [
            "",
            "\\kern-1em",
            "\\kern-99999999999999999999em",
            "\\rule{0em}{0em}",
        ]
        .map(String::from);
        for tex in nothing.into_iter().chain(made_of(&pieces, 1_000)) {
            let open = tex
                .matches('{')
                .count()
                .saturating_sub(tex.matches('}').count());
            let tex = tex + &"}".repeat(open);
            let Ok(typeset) = typeset(&Formula { tex, display: true }) else {
                continue;
            };
            drawn += 1;
            for em in [7.3, 16.94, 61.7] {
                let whole = Extent::new(&typeset, em);
                // As if a tile's edge fell here, within the formula.
                let within = |left: &i32| *left == 0 || *left < whole.width;
                for left in [0, 3, 11].into_iter().filter(within) {
                    let extent = Extent {
                        left: whole.left + left,
                        width: (whole.width - left).min(900),
                        height: whole.height.min(900),
                        ..whole
                    };
                    let sight = -10..2_000;
                    for tile in extent.tiles(sight.clone(), sight) {
                        draw(&typeset, &extent, tile, Color32::WHITE);
                    }
                }
            }
        }
        assert!(drawn > 200, "{drawn}");
    }

    /// A frame leaves to another thread what it has no time for.
    #[test]
    fn a_tile_is_drawn_whole_or_not_at_all() {
        let half = laid("\\frac{a}{b}");
        let extent = Extent::new(&half, 34.0);
        let by = |until| super::draw(&half, &extent, (0, 0), Color32::WHITE, until);
        let now = Instant::now();
        assert_eq!(by(Some(now)), None);
        let later = now + Duration::from_secs(3_600);
        assert_eq!(by(Some(later)), by(None));
        assert!(by(None).is_some());
    }

    #[test]
    fn a_colour_of_its_own_stays_and_the_rest_takes_the_ink() {
        let two = laid("\\textcolor{red}{\\rule{1em}{1em}}\\rule{1em}{1em}");
        let extent = Extent::new(&two, 20.0);
        let image = draw(&two, &extent, (0, 0), Color32::from_rgb(0, 0, 255));
        let at = |x: i32| image.pixels[(10 * image.width() as i32 + x - extent.left) as usize];
        assert_eq!(at(10), Color32::from_rgb(255, 0, 0));
        assert_eq!(at(30), Color32::from_rgb(0, 0, 255));
    }
}
