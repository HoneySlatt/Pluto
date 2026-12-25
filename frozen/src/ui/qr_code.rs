//! A QR code (ISO/IEC 18004), its modules drawn as rectangles: dark on a light ground whatever the
//! theme, with the empty margin the standard asks for, each module a whole number of the screen's
//! pixels.
//!
//! What a code says may be a secret, which any camera reads from it: a `Symbol` has no `Debug`, and
//! only what holds it draws it.

use eframe::egui::emath::GuiRounding;
use eframe::egui::{Color32, CornerRadius, Mesh, Pos2, Rect, Shape, Ui, Vec2};
use qrcode::{Color, EcLevel, QrCode};

/// The light modules that the standard asks for around the others.
const QUIET: usize = 4;
/// The most modules on a side (version 6, 106 bytes): beyond, `SIDE` leaves them too small.
const LARGEST: usize = 41;
/// The side of the drawn square at most, in points. On a 4K screen of 27 inches at scale 1, the
/// smallest there is, this is 5 cm: a pairing link's modules are then 1.1 mm wide, and those of the
/// largest code 0.9 mm. A phone 40 cm away gives them 3.7 and 3.2 pixels of a picture 1920 wide,
/// which its reader reads a little blurred too (`aCodeIsReadAtArmsLength` in
/// `android/app/src/test/kotlin/app/pluto/mobile/QrReaderTest.kt`).
const SIDE: f32 = 320.0;

/// A text as a QR code.
pub(super) struct Symbol(QrCode);

impl Symbol {
    /// None when `text` takes a code that a phone could not read off the screen. A dirty or
    /// glaring screen may hide 15 % of the code (level M, as T3's).
    pub fn of(text: &str) -> Option<Self> {
        let code = QrCode::with_error_correction_level(text, EcLevel::M).ok()?;
        (code.width() <= LARGEST).then_some(Self(code))
    }

    /// Draws the code at `at`, at most `room` wide. Returns the place it takes, its margin
    /// included.
    pub fn paint(&self, ui: &Ui, at: Pos2, room: f32) -> Rect {
        let pixels = ui.pixels_per_point();
        let modules = self.0.width();
        let across = modules + 2 * QUIET;
        // A module cut by a pixel would be grey at its edge, and wider or narrower than the next.
        let module = (room.min(SIDE) * pixels / across as f32).floor().max(1.0) / pixels;
        let corner = at.round_to_pixels(pixels);
        let place = Rect::from_min_size(corner, Vec2::splat(across as f32 * module));
        let painter = ui.painter();
        painter.rect_filled(place, CornerRadius::same(8), Color32::WHITE);

        let along = |start: f32, module_at: usize| start + (QUIET + module_at) as f32 * module;
        // One mesh, which is not smoothed at its edges as shapes are.
        let mut mesh = Mesh::default();
        for y in 0..modules {
            let mut x = 0;
            while x < modules {
                let dark = |x: &usize| self.0[(*x, y)] == Color::Dark;
                let end = x + (x..modules).take_while(dark).count();
                if end > x {
                    let min = Pos2::new(along(corner.x, x), along(corner.y, y));
                    let max = Pos2::new(along(corner.x, end), along(corner.y, y + 1));
                    mesh.add_colored_rect(Rect::from_min_max(min, max), Color32::BLACK);
                }
                x = end + 1;
            }
        }
        painter.add(Shape::mesh(mesh));
        place
    }
}

#[cfg(test)]
pub(super) mod tests {
    use eframe::egui::{self, epaint::ClippedPrimitive};

    use super::*;

    /// The margin of the standard, in modules, whatever `QUIET` says.
    const MARGIN: usize = 4;

    /// The modules, one row on a line, `#` for the dark ones.
    fn rows(symbol: &Symbol) -> String {
        symbol.0.to_debug_str('#', '.')
    }

    /// The example of the standard's annex I: "01234567" in version 1 at level M.
    #[test]
    fn the_standards_example_is_drawn_as_it_shows() {
        let example = "\
#######..#.##.#######
#.....#..####.#.....#
#.###.#.#.....#.###.#
#.###.#.##....#.###.#
#.###.#.#.###.#.###.#
#.....#.#...#.#.....#
#######.#.#.#.#######
........#..##........
#.#####..#..#.#####..
...#.#.##.#.#..#.##..
..#...##.#.#.#..#####
....#....#.....####..
...######..#.#..#....
........#.#####..##..
#######..##.#.##.....
#.....#.#.#####...#.#
#.###.#.#...#..#.##..
#.###.#.##..#..#.....
#.###.#.#.##.#..#.#..
#.....#........##.##.
#######.####.#..#.#..";
        assert_eq!(rows(&Symbol::of("01234567").unwrap()), example);
    }

    /// The codes that the Android app's tests read are this generator's.
    #[test]
    fn the_phones_tests_read_these_very_codes() {
        let link = "http://192.168.1.4:3773/pair#token=PAIRCODE7Q2X";
        let long = format!(
            "https://{}.example.org/pair#token=PAIRCODE7Q2X",
            "a".repeat(63)
        );
        let kept = [
            include_str!("../../../android/app/src/test/resources/pairing-code.txt"),
            include_str!("../../../android/app/src/test/resources/largest-code.txt"),
        ];
        for (text, kept) in [link, &long].into_iter().zip(kept) {
            assert_eq!(rows(&Symbol::of(text).unwrap()), kept.trim_end(), "{text}");
        }
    }

    #[test]
    fn a_text_that_makes_too_large_a_code_makes_none() {
        assert_eq!(Symbol::of(&"a".repeat(106)).unwrap().0.width(), LARGEST);
        for length in [107, 2_331, 2_332, 100_000] {
            assert!(Symbol::of(&"a".repeat(length)).is_none(), "{length}");
        }
    }

    /// Reads back what a frame draws: each code on it as the text it says, rebuilt from the dark
    /// rectangles in the screen's own pixels, after checking that they are whole ones, on a white
    /// ground whose margin is whole too.
    pub(in crate::ui) fn drawn(
        ctx: &egui::Context,
        shapes: &[egui::epaint::ClippedShape],
    ) -> Vec<String> {
        let pixels = ctx.pixels_per_point();
        let mut grounds: Vec<Rect> = Vec::new();
        let mut codes = Vec::new();
        for clipped in shapes {
            match &clipped.shape {
                Shape::Rect(shape) if shape.fill == Color32::WHITE => grounds.push(shape.rect),
                Shape::Mesh(mesh) if mesh.vertices.iter().all(|v| v.color == Color32::BLACK) => {
                    let ground = *grounds.last().expect("a code has a light ground");
                    let shown = clipped.clip_rect.contains_rect(ground);
                    assert!(shown, "{ground:?} is cut by {:?}", clipped.clip_rect);
                    codes.push(read(ground, mesh, pixels));
                }
                _ => {}
            }
        }
        codes
    }

    fn read(ground: Rect, mesh: &Mesh, pixels: f32) -> String {
        let whole = |points: f32| {
            let at = points * pixels;
            assert!((at - at.round()).abs() < 0.01, "{at} is not a whole pixel");
            at.round() as usize
        };
        let (left, top) = (whole(ground.left()), whole(ground.top()));
        let side = whole(ground.right()) - left;
        assert_eq!(whole(ground.bottom()) - top, side);
        let mut dark = vec![vec![false; side]; side];
        for corners in mesh.vertices.chunks(4) {
            let rect = Rect::from_points(&[corners[0].pos, corners[3].pos]);
            for row in &mut dark[whole(rect.top()) - top..whole(rect.bottom()) - top] {
                row[whole(rect.left()) - left..whole(rect.right()) - left].fill(true);
            }
        }
        // The first row that has any is the top of a finder pattern, seven modules wide.
        let start = dark.iter().position(|row| row.contains(&true)).unwrap();
        let edge = dark[start].iter().position(|dark| *dark).unwrap();
        let finder = dark[start][edge..].iter().take_while(|dark| **dark).count();
        assert_eq!(finder % 7, 0, "a finder of {finder} pixels");
        let module = finder / 7;
        assert_eq!((start, edge), (MARGIN * module, MARGIN * module));
        assert_eq!(side % module, 0);
        let modules = side / module - 2 * MARGIN;
        let cell = |x: usize, y: usize| {
            let (left, top) = ((MARGIN + x) * module, (MARGIN + y) * module);
            let within = dark[top..top + module].iter();
            let mut within = within.flat_map(|row| &row[left..left + module]);
            let first = *within.next().unwrap();
            assert!(within.all(|dark| *dark == first), "{x}, {y} is cut");
            if first { '#' } else { '.' }
        };
        let line = |y: usize| -> String { (0..modules).map(|x| cell(x, y)).collect() };
        (0..modules).map(line).collect::<Vec<_>>().join("\n")
    }

    /// What `drawn` returns for a code that says `text`.
    pub(in crate::ui) fn code_of(text: &str) -> String {
        rows(&Symbol::of(text).expect("a short text"))
    }

    fn frame(pixels: f32, at: Pos2, room: f32, text: &str) -> (Rect, Vec<String>, f32) {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 800.0));
        let mut place = Rect::NOTHING;
        let mut output = None;
        // The first frame learns the scale.
        for _ in 0..2 {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            viewport.native_pixels_per_point = Some(pixels);
            let symbol = Symbol::of(text).unwrap();
            let mut drawn = ctx.run_ui(input, |ui| place = symbol.paint(ui, at, room));
            drawn.textures_delta.clear();
            output = Some(drawn);
        }
        let output = output.unwrap();
        let codes = drawn(&ctx, &output.shapes);
        // The tessellator leaves the mesh as it is.
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        let exact = primitives.iter().any(|ClippedPrimitive { primitive, .. }| {
            matches!(primitive, egui::epaint::Primitive::Mesh(mesh)
                if mesh.vertices.iter().any(|v| v.color == Color32::BLACK))
        });
        assert!(exact);
        (place, codes, output.pixels_per_point)
    }

    #[test]
    fn a_code_is_sharp_at_every_scale() {
        let link = "http://192.168.1.4:3773/pair#token=PAIRCODE7Q2X";
        for pixels in [1.0, 1.1, 1.25, 1.333, 1.5, 1.75, 2.0, 3.0] {
            for at in [Pos2::new(20.0, 20.0), Pos2::new(33.37, 41.81)] {
                for room in [260.0, 700.0] {
                    let (place, codes, scale) = frame(pixels, at, room, link);
                    assert_eq!(scale, pixels);
                    assert_eq!(codes, [code_of(link)], "{pixels} {at:?} {room}");
                    assert!(place.width() <= room.min(SIDE) + 0.01);
                    // As large as whole modules let it be.
                    assert!(place.width() > room.min(SIDE) - 42.0 / pixels);
                }
            }
        }
    }

    /// 6 pixels are 0.9 mm on the smallest screen that `SIDE` thinks of.
    #[test]
    fn the_largest_code_keeps_modules_that_a_phone_sees() {
        let (place, codes, _) = frame(1.0, Pos2::ZERO, SIDE, &"a".repeat(106));
        assert_eq!(codes.len(), 1);
        let module = place.width() / (LARGEST + 2 * MARGIN) as f32;
        assert!(module >= 6.0, "{module}");
    }
}
