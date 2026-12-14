//! Pluto's logo, the amber planet: `assets/logo/pluto.png`, drawn from the
//! logo's SVG (`assets/logo/README.md`), resampled to the exact pixel size it
//! is shown at and cached per context. The logo never moves, so it never asks
//! for a frame: nothing redraws while there is nothing to do.
use std::collections::HashMap;

use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle, TextureOptions, Ui, Vec2};

/// The logo cropped to the planet, 512 pixels wide.
const PNG: &[u8] = include_bytes!("../../../assets/logo/pluto.png");
/// Width over height, the PNG's.
pub const ASPECT: f32 = 512.0 / 404.0;

type Cache = HashMap<[u32; 2], TextureHandle>;

/// The logo at `size` physical pixels, its alpha premultiplied, so that
/// resampling does not darken its edges with the transparent pixels' black.
fn image(size: [u32; 2]) -> Option<egui::ColorImage> {
    let mut source = image::load_from_memory_with_format(PNG, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    for pixel in source.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    let resized = image::imageops::resize(
        &source,
        size[0],
        size[1],
        image::imageops::FilterType::Triangle,
    );
    Some(egui::ColorImage::from_rgba_premultiplied(
        [size[0] as usize, size[1] as usize],
        resized.as_raw(),
    ))
}

/// The logo at `size` physical pixels, resampled once per size.
fn texture(ctx: &egui::Context, size: [u32; 2]) -> Option<TextureHandle> {
    let id = egui::Id::new("pluto-logo-textures");
    if let Some(texture) =
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).get(&size).cloned())
    {
        return Some(texture);
    }
    let texture = ctx.load_texture(
        format!("pluto-logo-{}x{}", size[0], size[1]),
        image(size)?,
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<Cache>(id);
        // A change of scale leaves the old sizes behind.
        if cache.len() >= 12 {
            cache.clear();
        }
        cache.insert(size, texture.clone());
    });
    Some(texture)
}

/// Paints the logo centered in `rect` at the largest size that fits, its box
/// snapped to physical pixels so that each texel lands on one pixel.
pub fn paint(ui: &Ui, rect: Rect) {
    let size = if rect.width() / rect.height() > ASPECT {
        Vec2::new(rect.height() * ASPECT, rect.height())
    } else {
        Vec2::new(rect.width(), rect.width() / ASPECT)
    };
    let ppp = ui.ctx().pixels_per_point();
    let pixels = [(size.x * ppp).round() as u32, (size.y * ppp).round() as u32];
    if pixels[0] == 0 || pixels[1] == 0 {
        return;
    }
    let size = Vec2::new(pixels[0] as f32, pixels[1] as f32) / ppp;
    let min = rect.center() - size / 2.0;
    let logo = Rect::from_min_size(
        Pos2::new((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp),
        size,
    );
    if let Some(texture) = texture(ui.ctx(), pixels) {
        ui.painter().image(
            texture.id(),
            logo,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The draft hero shows the logo while the client rests: once egui's first
    /// passes have settled, drawing it must ask for no further frame. This
    /// checks the logo alone; the hero sits in `chat.rs`, whose frames at rest
    /// the rivals' bench counts (`docs/measurements.md`).
    #[test]
    fn the_logo_asks_for_no_repaint() {
        let ctx = egui::Context::default();
        let mut delay = std::time::Duration::ZERO;
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                paint(ui, Rect::from_min_size(Pos2::ZERO, Vec2::new(72.0, 60.0)));
            });
            output.textures_delta.clear();
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert_eq!(delay, std::time::Duration::MAX);
    }

    #[test]
    fn the_png_has_the_aspect_the_layout_assumes() {
        let png = image::load_from_memory_with_format(PNG, image::ImageFormat::Png)
            .expect("the logo decodes");
        assert_eq!(png.width() as f32 / png.height() as f32, ASPECT);
    }

    /// Edges: a size of one pixel, and a size above the source's, still give
    /// an image of exactly the size asked; its transparent corner stays clear.
    #[test]
    fn the_logo_resamples_to_any_size() {
        for size in [[1, 1], [18, 14], [91, 72], [1024, 808]] {
            let image = image(size).expect("the logo resamples");
            assert_eq!(image.size, [size[0] as usize, size[1] as usize]);
        }
        let image = image([91, 72]).expect("the logo resamples");
        assert_eq!(image.pixels[0], Color32::TRANSPARENT);
    }
}
