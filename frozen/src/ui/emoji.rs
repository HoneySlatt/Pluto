//! Color emoji for project icons. epaint draws no color fonts, so the emoji's
//! bitmap is read from the system's color emoji font (located through
//! fontconfig, as the browser's would be) and drawn as an image; without one,
//! egui's monochrome emoji font is used. Also `firstEmoji`
//! (`projectIconOptions.ts`).
//!
//! Only the sequence's base glyph is looked up: ZWJ sequences and skin tones
//! show their first emoji. The 128px bitmap is downscaled on the CPU to the
//! drawn pixel size (area filtering, like the browser's), since sampling it
//! straight down to icon sizes aliases.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle, Ui, Vec2};
use pluto_core::undrawn::pictographic;
use skrifa::bitmap::{BitmapData, BitmapStrikes};
use skrifa::instance::Size;
use skrifa::{FontRef, MetadataProvider};
use unicode_segmentation::UnicodeSegmentation;

/// How many bitmaps, and textures, are kept; more only when more are in view.
const KEPT: usize = 64;

/// The bitmap of an emoji as the font has it, and its height in ems.
type Decoded = Option<(Arc<image::RgbaImage>, f32)>;

/// What was drawn lately in a context.
#[derive(Default)]
struct Drawn {
    decoded: Kept<String, Decoded>,
    /// By emoji, whether it is gray, and height.
    textures: Kept<(String, bool, u32), TextureHandle>,
}

/// Values made once each, with the pass that last asked for them.
struct Kept<K, V>(HashMap<K, (V, u64)>);

impl<K, V> Default for Kept<K, V> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<K: Hash + Eq, V: Clone> Kept<K, V> {
    /// The value of `key`, `make`d in this `pass` if it is not kept.
    fn get(&mut self, key: K, pass: u64, make: impl FnOnce() -> V) -> V {
        if let Some((value, used)) = self.0.get_mut(&key) {
            *used = pass;
            return value.clone();
        }
        if self.0.len() >= KEPT {
            self.0.retain(|_, (_, used)| *used + 1 >= pass);
        }
        self.0.entry(key).or_insert((make(), pass)).0.clone()
    }
}

/// The color emoji font, once read: `None` while it loads, then its bytes if the system has
/// one. It is read off the interface's thread, which would otherwise wait on `fc-match` and
/// some ten megabytes of disk the first time an emoji is drawn; `ctx` repaints once it is in.
fn font_bytes(ctx: &egui::Context) -> Option<Option<&'static [u8]>> {
    static FONT: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static LOADING: std::sync::Once = std::sync::Once::new();
    if let Some(font) = FONT.get() {
        return Some(font.as_deref());
    }
    LOADING.call_once(|| {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = FONT.set(read_color_font());
            ctx.request_repaint();
        });
    });
    None
}

/// The system's color emoji font, located through fontconfig.
fn read_color_font() -> Option<Vec<u8>> {
    let output = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "emoji:color=true"])
        .output()
        .ok()?;
    let path = String::from_utf8(output.stdout).ok()?;
    let bytes = std::fs::read(path.trim()).ok()?;
    // Only a font with bitmap strikes (CBDT or sbix) can be drawn here.
    let font = FontRef::new(&bytes).ok()?;
    (!BitmapStrikes::new(&font).is_empty()).then_some(bytes)
}

/// The emoji's bitmap as premultiplied RGBA, from its first glyph the font
/// maps, and its height in ems (Noto's 128px rows at 109 ppem).
fn decode(font: &[u8], emoji: &str) -> Option<(image::RgbaImage, f32)> {
    let font = FontRef::new(font).ok()?;
    let charmap = font.charmap();
    let glyph = emoji
        .chars()
        .filter(|c| !matches!(*c as u32, 0xFE0F | 0x200D))
        .find_map(|c| charmap.map(c))?;
    let bitmap = BitmapStrikes::new(&font).glyph_for_size(Size::new(128.0), glyph)?;
    let BitmapData::Png(png) = bitmap.data else {
        return None;
    };
    let mut image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    premultiply(&mut image);
    let ems = bitmap.height as f32 / bitmap.ppem_y.max(1.0);
    Some((image, ems))
}

/// Premultiplies alpha, so filtering does not bleed transparent black in.
pub(crate) fn premultiply(image: &mut image::RgbaImage) {
    for pixel in image.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let scale = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
        pixel.0 = [scale(r), scale(g), scale(b), a];
    }
}

/// `emoji` in `font` at `size`, as a texture resized for the screen.
fn drawn(
    ctx: &egui::Context,
    font: &[u8],
    emoji: &str,
    size: f32,
    grayscale: bool,
) -> Option<TextureHandle> {
    let pass = ctx.cumulative_pass_nr();
    let drawn = ctx.data_mut(|data| {
        let drawn: &mut Arc<Mutex<Drawn>> = data.get_temp_mut_or_default(egui::Id::NULL);
        drawn.clone()
    });
    let mut drawn = drawn.lock().ok()?;
    let (source, ems) = drawn.decoded.get(emoji.to_owned(), pass, || {
        decode(font, emoji).map(|(image, ems)| (Arc::new(image), ems))
    })?;
    let height = (size * ems * ctx.pixels_per_point()).round().max(1.0) as u32;
    let key = (emoji.to_owned(), grayscale, height);
    let texture = || texture(ctx, emoji, &source, grayscale, height);
    Some(drawn.textures.get(key, pass, texture))
}

/// The emoji's texture at `height` physical pixels, from its decoded bitmap `source`.
fn texture(
    ctx: &egui::Context,
    emoji: &str,
    source: &image::RgbaImage,
    grayscale: bool,
    height: u32,
) -> TextureHandle {
    let width = (source.width() as f32 * height as f32 / source.height().max(1) as f32)
        .round()
        .max(1.0) as u32;
    let resized = if height < source.height() {
        let filter = image::imageops::FilterType::Triangle;
        image::imageops::resize(source, width, height, filter)
    } else {
        source.clone()
    };
    let mut image = egui::ColorImage::from_rgba_premultiplied(
        [resized.width() as usize, resized.height() as usize],
        resized.as_raw(),
    );
    if grayscale {
        // CSS `grayscale`: Rec. 709 luma.
        for pixel in &mut image.pixels {
            let [r, g, b, a] = pixel.to_array();
            let luma = (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32).round() as u8;
            *pixel = Color32::from_rgba_premultiplied(luma, luma, luma, a);
        }
    }
    let name = format!("emoji:{emoji}:{grayscale}:{height}");
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

/// Paints `emoji` at the font size `size`, centered on `center`.
pub fn paint(ui: &Ui, center: Pos2, size: f32, emoji: &str) {
    paint_faded(ui, center, size, emoji, 1.0);
}

/// `paint` at an opacity (the text color's alpha applies to emoji).
pub fn paint_faded(ui: &Ui, center: Pos2, size: f32, emoji: &str, alpha: f32) {
    paint_with(ui, center, size, emoji, alpha, false);
}

/// `opacity-40 grayscale`: a parked sidebar row's icon.
pub fn paint_dimmed(ui: &Ui, center: Pos2, size: f32, emoji: &str) {
    paint_with(ui, center, size, emoji, 0.4, true);
}

fn paint_with(ui: &Ui, center: Pos2, size: f32, emoji: &str, alpha: f32, grayscale: bool) {
    let tint = crate::theme::alpha(Color32::WHITE, alpha);
    let ppp = ui.ctx().pixels_per_point();
    // While the font loads, for a few frames once, the emoji waits rather than showing in
    // monochrome first.
    let Some(font) = font_bytes(ui.ctx()) else {
        return;
    };
    let texture = font.and_then(|font| drawn(ui.ctx(), font, emoji, size, grayscale));
    if let Some(texture) = texture {
        let [w, h] = texture.size();
        // One texel per physical pixel, on the pixel grid.
        let size = Vec2::new(w as f32, h as f32);
        let origin = center.to_vec2() * ppp - size / 2.0;
        // A half-pixel offset rounds up, like the browser places the glyph.
        let min = Pos2::new(origin.x.round(), origin.y.floor()) / ppp;
        let rect = Rect::from_min_size(min, size / ppp);
        ui.painter().image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            tint,
        );
        return;
    }
    let galley =
        ui.painter()
            .layout_no_wrap(emoji.to_owned(), egui::FontId::proportional(size), tint);
    let pos = center - galley.size() / 2.0;
    ui.painter().galley(pos, galley, tint);
}

/// `firstEmoji`: the first grapheme when it is an emoji, a flag or a keycap.
pub fn first_emoji(value: &str) -> Option<String> {
    let segment = value.trim().graphemes(true).next()?;
    let chars: Vec<char> = segment.chars().collect();
    let flag = chars.len() == 2
        && chars
            .iter()
            .all(|c| (0x1F1E6..=0x1F1FF).contains(&(*c as u32)));
    let keycap = matches!(chars.first(), Some('#' | '*' | '0'..='9'))
        && chars.last() == Some(&'\u{20E3}')
        && chars.len() <= 3;
    (chars.iter().any(|c| pictographic(*c)) || flag || keycap).then(|| segment.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_emoji_follows_upstream() {
        assert_eq!(first_emoji(" 🚀 rocket").as_deref(), Some("🚀"));
        assert_eq!(first_emoji("🛠️").as_deref(), Some("🛠️"));
        assert_eq!(first_emoji("🇫🇷").as_deref(), Some("🇫🇷"));
        assert_eq!(first_emoji("1️⃣").as_deref(), Some("1️⃣"));
        assert_eq!(first_emoji("abc"), None);
        assert_eq!(first_emoji("  "), None);
    }

    /// Emoji that are not in view any more leave; those in view are drawn once. Without a color font
    /// there is nothing to keep.
    #[test]
    fn the_emoji_kept_are_bounded() {
        let ctx = egui::Context::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while font_bytes(&ctx).is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // How many textures are made for a frame with these emoji.
        let made = |emoji: std::ops::Range<u32>| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for emoji in emoji.clone() {
                    let emoji = char::from_u32(emoji).expect("a character").to_string();
                    paint(ui, Pos2::new(20.0, 20.0), 16.0, &emoji);
                }
            });
            let made = output.textures_delta.set.len();
            output.textures_delta.clear();
            made
        };
        let page = KEPT as u32 / 2;
        for first in (0x1F400..0x1F500).step_by(page as usize) {
            made(first..first + page);
            assert_eq!(made(first..first + page), 0, "{first:x}");
        }
        // One more is the letters'.
        let kept = ctx.tex_manager().read().num_allocated();
        assert!(kept <= KEPT + 1, "{kept}");
        // More than are kept, all in view.
        let many = 0x1F400..0x1F400 + KEPT as u32 + 8;
        made(many.clone());
        assert_eq!(made(many), 0);
    }

    /// The font is read off the calling thread, then kept: the calls answer "loading" until it
    /// is in, whether or not the system has a color emoji font.
    #[test]
    fn the_font_loads_in_the_background() {
        let ctx = egui::Context::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let font = loop {
            if let Some(font) = font_bytes(&ctx) {
                break font;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the font never loaded"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!(font_bytes(&ctx), Some(font));
    }
}
