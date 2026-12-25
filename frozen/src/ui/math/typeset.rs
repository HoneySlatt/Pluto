//! From LaTeX to what to draw, through RaTeX (ADR-0104), behind a fence: the text comes from a model,
//! which may write anything.
//!
//! RaTeX 0.1.16 bounds its macros (1,000 expansions), its recursion and the items it gives. What it
//! leaves open was found by reading it and by feeding it, and is closed here:
//!
//! - the column count of `alignat` is allocated as it is written: 99999999999 ends the process;
//! - a long run of digits costs the square of its length;
//! - `\href` around a negative kern panics;
//! - its time grows with the text: past `LONGEST` a formula stays text.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use ratex_font::{FontId, katex_ttf_glyph_char};
use ratex_layout::{
    FallbackGlyphMetrics, LayoutOptions, layout_with_fallback_metrics, to_display_list,
    validate_layout,
};
use ratex_parser::macro_expander::MacroDefinition;
use ratex_parser::{ParseError, Parser};
use ratex_types::{Color, DisplayItem, DisplayList, MathStyle, PathCommand};
use skrifa::metrics::GlyphMetrics;
use skrifa::{FontRef, GlyphId, MetadataProvider};

use super::Formula;

/// The longest formula typeset, in bytes: at worst some 70 ms, on the thread that typesets.
pub(super) const LONGEST: usize = 5_000;
/// The longest run of digits: past it RaTeX's time grows with its square.
const LONGEST_NUMBER: usize = 200;
/// The widest and tallest, in em, for the arithmetic of what draws it.
const WIDEST: f64 = 5_000.0;
const TALLEST: f64 = 2_000.0;

/// The colour RaTeX is given for the text's: none a formula can name.
pub(super) const TEXT_COLOR: Color = Color::new(-1.0, -1.0, -1.0, 1.0);

/// A formula laid out: what to draw and where, in em, down from its top left corner. Its width, height
/// and depth are finite, never negative, and within `WIDEST` and `TALLEST`: what draws it counts on it.
#[derive(Debug)]
pub(super) struct Typeset {
    pub(super) list: DisplayList,
    /// Some of it has a colour of its own (`\color`).
    pub(super) colored: bool,
}

/// The room a formula takes in its line, in em.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Size {
    pub(super) width: f32,
    /// Above the baseline, and below.
    pub(super) height: f32,
    pub(super) depth: f32,
}

impl Typeset {
    pub(super) fn size(&self) -> Size {
        Size {
            width: self.list.width as f32,
            height: self.list.height as f32,
            depth: self.list.depth as f32,
        }
    }

    /// The bytes it holds, with what the allocator adds to each of its parts.
    pub(super) fn weight(&self) -> usize {
        const ALLOCATION: usize = 16;
        let part = |item: &DisplayItem| match item {
            DisplayItem::GlyphPath { font, .. } => font.capacity() + ALLOCATION,
            DisplayItem::Path { commands, .. } => {
                commands.capacity() * size_of::<PathCommand>() + ALLOCATION
            }
            DisplayItem::Line { .. } | DisplayItem::Rect { .. } => 0,
        };
        size_of::<Self>()
            + self.list.items.capacity() * size_of::<DisplayItem>()
            + self.list.items.iter().map(part).sum::<usize>()
    }
}

/// `formula` laid out, or why it cannot be.
pub(super) fn typeset(formula: &Formula) -> Result<Typeset, String> {
    let tex = formula.tex.as_str();
    if tex.len() > LONGEST {
        return Err(format!("Too long to typeset: over {LONGEST} bytes"));
    }
    let numbers = tex.as_bytes().split(|byte| !byte.is_ascii_digit());
    if numbers.map(<[u8]>::len).max() >= Some(LONGEST_NUMBER) {
        return Err(format!("A number of over {LONGEST_NUMBER} digits"));
    }
    // RaTeX is young: what still panics in it leaves the formula as text, and the client running.
    // Nothing outlives the call that a panic could leave half done.
    catch_unwind(AssertUnwindSafe(|| lay_out(formula)))
        .unwrap_or_else(|_| Err("This formula could not be typeset".into()))
}

fn lay_out(formula: &Formula) -> Result<Typeset, String> {
    let tex = formula.tex.as_str();
    let tree = parser(tex).parse().map_err(|error| error.message)?;
    let mut options = LayoutOptions::default().with_color(TEXT_COLOR);
    if !formula.display {
        options = options.with_style(MathStyle::Text);
    }
    let laid = layout_with_fallback_metrics(&tree, &options, Arc::new(stand_ins(tex)));
    validate_layout(&laid)?;
    let mut list = to_display_list(&laid);
    // A formula that draws nothing keeps the negative width of its spaces (`\kern-1em`), and rounding
    // leaves a hair less than nothing: neither takes room.
    for size in [&mut list.width, &mut list.depth] {
        if *size < 0.0 {
            *size = 0.0;
        }
    }
    // None of them holds what is no number.
    let within = |size: f64, most: f64| (0.0..=most).contains(&size);
    if !within(list.width, WIDEST)
        || !within(list.height, TALLEST)
        || !within(list.height + list.depth, TALLEST)
    {
        return Err("Too large to typeset".into());
    }
    let mut colored = false;
    for item in &list.items {
        let color = match item {
            DisplayItem::GlyphPath {
                font,
                char_code,
                color,
                ..
            } => {
                if glyph(font, *char_code).is_none() {
                    let missing = char::from_u32(*char_code).unwrap_or(char::REPLACEMENT_CHARACTER);
                    return Err(format!("No font here has “{missing}”"));
                }
                color
            }
            DisplayItem::Line { color, .. }
            | DisplayItem::Rect { color, .. }
            | DisplayItem::Path { color, .. } => color,
        };
        colored |= *color != TEXT_COLOR;
    }
    Ok(Typeset { list, colored })
}

/// RaTeX's parser without the commands that KaTeX refuses to a text it does not trust, nor those an
/// answer has no use for: what a formula defines could grow without end, and an address or a file it
/// names would act from within a text.
fn parser(tex: &str) -> Parser<'_> {
    let mut parser = Parser::new(tex);
    let mut refuse = |names: &[&str], refusal: MacroDefinition| {
        for name in names {
            parser.gullet.set_macro((*name).into(), refusal.clone());
        }
    };
    refuse(
        &[
            "\\def",
            "\\gdef",
            "\\edef",
            "\\xdef",
            "\\let",
            "\\futurelet",
            "\\global",
            "\\long",
            "\\newcommand",
            "\\renewcommand",
            "\\providecommand",
            "\\noexpand",
            "\\expandafter",
        ],
        MacroDefinition::Function(|_| Err(ParseError::msg("Definitions are not supported"))),
    );
    refuse(
        &[
            "\\href",
            "\\url",
            "\\includegraphics",
            "\\htmlClass",
            "\\htmlData",
            "\\htmlId",
            "\\htmlStyle",
        ],
        MacroDefinition::Function(|_| {
            Err(ParseError::msg("Links, images and HTML are not supported"))
        }),
    );
    // `\begin` reads the environment's name, and the column count that some take, before RaTeX does:
    // it answers with the same tokens, last one first as the expander keeps them.
    let begin = MacroDefinition::Function(|gullet| {
        let mut token = gullet.future().clone();
        token.noexpand = false;
        let mut word = |text: &str| {
            token.text = text.into();
            token.clone()
        };
        let name = gullet.consume_arg(None)?.tokens;
        let text: String = name.iter().rev().map(|token| token.text.as_str()).collect();
        let letter = |c: char| c.is_ascii_alphabetic() || c == '*';
        if text.is_empty() || !text.chars().all(letter) {
            return Err(ParseError::msg(format!("No such environment: {text}")));
        }
        let mut tokens = Vec::with_capacity(name.len() + 8);
        if matches!(text.as_str(), "alignat" | "alignat*" | "alignedat") {
            let columns = gullet.consume_arg(None)?.tokens;
            let digit = |text: &str| matches!(text.as_bytes(), [b'0'..=b'9']);
            if !(1..=2).contains(&columns.len()) || !columns.iter().all(|c| digit(&c.text)) {
                let refusal = format!("{text} takes its number of columns, up to 99");
                return Err(ParseError::msg(refusal));
            }
            tokens.push(word("}"));
            tokens.extend(columns);
            tokens.push(word("{"));
        }
        tokens.push(word("}"));
        tokens.extend(name);
        tokens.push(word("{"));
        let mut begin = word("\\begin");
        begin.noexpand = true;
        tokens.push(begin);
        Ok(tokens)
    });
    parser.gullet.set_macro("\\begin".into(), begin);
    parser
}

/// The client's own font, for what the KaTeX fonts lack: `€`, Cyrillic within `\text{…}`.
const STAND_IN: &[u8] = include_bytes!("../../../../assets/fonts/Geist-Regular.otf");

/// The room the stand-in's glyphs take, for the characters of `tex`.
fn stand_ins(tex: &str) -> HashMap<char, FallbackGlyphMetrics> {
    let Ok(font) = FontRef::new(STAND_IN) else {
        return HashMap::new();
    };
    let one = skrifa::instance::Size::new(1.0);
    let metrics: GlyphMetrics = font.glyph_metrics(one, skrifa::instance::LocationRef::default());
    let charmap = font.charmap();
    let mut rooms = HashMap::new();
    for c in tex.chars().filter(|c| !c.is_ascii()) {
        if let Some(glyph) = charmap.map(c) {
            let bounds = metrics.bounds(glyph).unwrap_or_default();
            rooms.insert(
                c,
                FallbackGlyphMetrics {
                    width: f64::from(metrics.advance_width(glyph).unwrap_or_default()),
                    height: f64::from(bounds.y_max.max(0.0)),
                    depth: f64::from((-bounds.y_min).max(0.0)),
                },
            );
        }
    }
    rooms
}

/// The glyph RaTeX means by `code` in `font`, or the stand-in's, with the font that has it.
pub(super) fn glyph(font: &str, code: u32) -> Option<(FontRef<'static>, GlyphId)> {
    let find = |font: FontRef<'static>, c: char| {
        let glyph = font
            .charmap()
            .map(c)
            .filter(|glyph| *glyph != GlyphId::NOTDEF)?;
        Some((font, glyph))
    };
    let own = FontId::parse(font).and_then(|id| {
        let bytes = ratex_katex_fonts::ttf_bytes(&format!("KaTeX_{font}.ttf"))?;
        // Always borrowed: the fonts are part of the program.
        let std::borrow::Cow::Borrowed(bytes) = bytes else {
            return None;
        };
        find(FontRef::new(bytes).ok()?, katex_ttf_glyph_char(id, code))
    });
    own.or_else(|| find(FontRef::new(STAND_IN).ok()?, char::from_u32(code)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inline(tex: impl Into<String>) -> Result<Typeset, String> {
        typeset(&Formula {
            tex: tex.into(),
            display: false,
        })
    }

    #[test]
    fn a_formula_gives_glyphs_rules_and_its_size() {
        let half = inline("\\frac{a}{b}").unwrap();
        let glyphs = |typeset: &Typeset| {
            let glyph = |item: &&DisplayItem| matches!(item, DisplayItem::GlyphPath { .. });
            typeset.list.items.iter().filter(glyph).count()
        };
        assert_eq!(glyphs(&half), 2);
        assert!(
            half.list
                .items
                .iter()
                .any(|item| matches!(item, DisplayItem::Line { .. }))
        );
        assert!(!half.colored);
        let block = Formula {
            tex: "\\frac{a}{b}".into(),
            display: true,
        };
        // On its own, a fraction is as tall as its letters ask.
        assert!(typeset(&block).unwrap().list.height > half.list.height * 1.2);
        assert!(inline("").unwrap().list.items.is_empty());
        assert!(inline("a\\textcolor{red}{b}").unwrap().colored);
    }

    #[test]
    fn what_katex_refuses_is_refused_with_its_words() {
        for (tex, words) in [
            ("\\foo", "Undefined control sequence: \\foo"),
            ("x^2^3", "Double superscript"),
            ("\\frac{a", "Unexpected end of input"),
            ("\\begin{foo}x\\end{foo}", "No such environment: foo"),
            ("\\def\\a{b}\\a", "Definitions are not supported"),
            ("\\newcommand{\\a}{b}\\a", "Definitions are not supported"),
            ("\\href{file:///etc/passwd}{x}", "Links, images and HTML"),
            ("\\url{https://example.com}", "Links, images and HTML"),
            ("\\includegraphics{/etc/passwd}", "Links, images and HTML"),
            ("\\htmlClass{a}{x}", "Links, images and HTML"),
            ("\\htmlStyle{color: red}{x}", "Links, images and HTML"),
            ("\\text{中文}", "No font here has “中”"),
        ] {
            let refused = inline(tex).expect_err(tex);
            assert!(refused.contains(words), "{tex}: {refused}");
        }
    }

    /// Each on its own: what one defines, another may expand without end.
    #[test]
    fn a_formula_defines_nothing() {
        for tex in [
            "\\def\\a{b}",
            "\\gdef\\a{b}",
            "\\edef\\a{b}",
            "\\xdef\\a{b}",
            "\\let\\a=b",
            "\\let\\a\\frac",
            "\\futurelet\\a bc",
            "\\global\\let\\a=b",
            "\\long\\def\\a{b}",
            "\\newcommand{\\a}{b}",
            "\\renewcommand{\\frac}{b}",
            "\\providecommand{\\a}{b}",
            "\\noexpand\\frac",
            "\\expandafter\\frac",
        ] {
            let refused = inline(format!("x + {tex} y")).expect_err(tex);
            assert_eq!(refused, "Definitions are not supported", "{tex}");
        }
    }

    /// Nothing that draws a formula has to ask again: no size is negative, without end, or no number.
    #[test]
    fn every_size_is_one_that_can_be_drawn() {
        let huge = "9".repeat(LONGEST_NUMBER - 1);
        let mut sizes = Vec::new();
        for tex in [
            "".to_owned(),
            " ".into(),
            "\\kern-1em".into(),
            "\\kern0em".into(),
            "\\kern-99999999999999999999em".into(),
            "\\kern99999999999999999999em".into(),
            format!("\\kern-{huge}em"),
            format!("\\kern{huge}em"),
            format!("\\kern-{huge}em\\kern{huge}em"),
            format!("\\rule{{{huge}em}}{{-{huge}em}}"),
            format!("\\raisebox{{{huge}em}}{{x}}"),
            format!("\\raisebox{{-{huge}em}}{{x}}"),
            "\\hspace{-3em}".into(),
            "\\!\\!\\!".into(),
            "\\text{ }\\kern-9em".into(),
            "\\rule{-1em}{1em}".into(),
            "\\rule{1em}{-1em}".into(),
            "\\rule{0em}{0em}".into(),
            "\\rule[-9em]{1em}{1em}".into(),
            "\\frac{\\kern-1em}{\\kern-2em}".into(),
            "\\sqrt{\\kern-1em}".into(),
            "\\boxed{\\kern-9em}".into(),
            "\\begin{matrix}\\kern-1em\\end{matrix}".into(),
            "x\\kern-9em".into(),
            "x\\llap{\\rule{99em}{1em}}".into(),
        ] {
            for display in [false, true] {
                let tex = tex.clone();
                if let Ok(typeset) = typeset(&Formula { tex, display }) {
                    sizes.push(typeset.size());
                }
            }
        }
        assert!(sizes.len() > 30, "{}", sizes.len());
        for Size {
            width,
            height,
            depth,
        } in sizes
        {
            assert!((0.0..=WIDEST as f32).contains(&width), "{width}");
            assert!((0.0..=TALLEST as f32).contains(&height), "{height}");
            assert!((0.0..=TALLEST as f32).contains(&depth), "{depth}");
        }
    }

    /// Its parts count, not their number: seven braces weigh as much as a thousand letters.
    #[test]
    fn a_formulas_weight_is_that_of_its_paths() {
        let braces = inline("\\overbrace{\\rule{99em}{1em}}".repeat(7)).unwrap();
        let letters = inline("x".repeat(100)).unwrap();
        assert!(braces.list.items.len() < letters.list.items.len());
        assert!(braces.weight() > 5 * letters.weight());
        let commands = braces.list.items.iter().map(|item| match item {
            DisplayItem::Path { commands, .. } => commands.len(),
            _ => 0,
        });
        let commands = commands.sum::<usize>() * size_of::<PathCommand>();
        assert!((commands..2 * commands).contains(&braces.weight()));
        assert!(letters.weight() > 100 * size_of::<DisplayItem>());
    }

    #[test]
    fn a_glyph_the_fonts_of_katex_lack_comes_from_the_clients() {
        for tex in [
            "\\text{5 €}",
            "\\text{Привет}",
            "\\text{é œ ß “x” —}",
            "α + é",
        ] {
            let typeset = inline(tex).unwrap_or_else(|error| panic!("{tex}: {error}"));
            assert!(typeset.list.width > 0.5, "{tex}");
        }
        // With the room it takes there.
        let width = |tex: &str| inline(tex).unwrap().list.width;
        assert!(width("\\text{Ж}") > 2.0 * width("\\text{і}"));
    }

    #[test]
    fn past_the_bounds_a_formula_says_so() {
        let long = "x+".repeat(LONGEST / 2);
        assert!(inline(long.clone() + "x").unwrap_err().contains("Too long"));
        assert!(inline(&long[1..]).is_ok());
        let digits = |count: usize| inline("1".repeat(count));
        assert!(digits(LONGEST_NUMBER).unwrap_err().contains("digits"));
        assert!(digits(LONGEST_NUMBER - 1).is_ok());
    }

    /// Each stops the process, or takes seconds, in RaTeX alone.
    #[test]
    fn what_ratex_leaves_open_is_closed() {
        for tex in [
            "\\begin{alignat}{99999999999}a\\end{alignat}".to_owned(),
            "\\begin{alignat*}{9999999}a\\end{alignat*}".into(),
            "\\begin{alignedat}{\\text{9999999}}a\\end{alignedat}".into(),
            "\\begin{\\text{matrix}}a\\end{matrix}".into(),
            "\\begin{al{igna}t}{9999999}a\\end{alignat}".into(),
            format!("\\kern{}", "1".repeat(LONGEST - 10)),
            "\\href{u}{g\\kern-10em}".into(),
            // More than what draws it can count.
            "\\rule{9999em}{1em}".into(),
            "\\rule{1em}{9999em}".into(),
        ] {
            assert!(inline(tex.as_str()).is_err(), "{tex:.40}");
        }
        assert!(inline("\\begin{alignat}{2}a&=b&c&=d\\end{alignat}").is_ok());
        assert!(inline("\\begin{alignedat}{10}a&=b\\end{alignedat}").is_ok());
    }

    /// The bounds of time and memory: run under `ulimit -v`, no formula may take more than a second
    /// even in a build that is not optimised, beside other work.
    #[test]
    fn a_hostile_formula_is_bounded() {
        let deep =
            |open: &str, close: &str| format!("{}x{}", open.repeat(1_000), close.repeat(1_000));
        let row = "1&".repeat(499) + "1\\\\";
        let matrix = format!("\\begin{{matrix}}{}\\end{{matrix}}", row.repeat(500));
        let fit = |unit: &str| unit.repeat(LONGEST / unit.len());
        let cases = [
            "x+".repeat(50_000),
            deep("{", "}"),
            deep("\\frac{", "}{y}"),
            deep("\\sqrt{", "}"),
            deep("\\left(", "\\right)"),
            matrix,
            "\\def\\a{\\a\\a}\\a".into(),
            "\\def\\a{\\b}\\def\\b{\\a}\\a".into(),
            "\\edef\\a{\\a\\a}\\a".into(),
            // As long as it is typeset, and the slowest found.
            fit("\\bmod "),
            fit("\\sqrt{x}"),
            fit("{"),
            fit("x_"),
            fit("\\text{-}"),
            fit("\\begin{matrix}"),
            fit("\\frac"),
        ];
        for tex in cases {
            for display in [false, true] {
                let tex = tex.clone();
                let begin = std::time::Instant::now();
                let _ = typeset(&Formula { tex, display });
                assert!(begin.elapsed().as_secs() < 1, "{:?}", begin.elapsed());
            }
        }
    }
}
