//! Large images made smaller before they are sent (`lib/imageCompression.ts`). An agent refuses one
//! of more than 2,000 pixels a side once a thread holds many, and every later message with it; the
//! server refuses one of more than 10 MiB. It runs where attachments are read, never on the
//! interface's thread.

use std::io::Cursor;
use std::sync::{Mutex, PoisonError};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngDecoder, PngEncoder};
use image::codecs::webp::{WebPDecoder, WebPEncoder};
use image::{DynamicImage, ImageEncoder, ImageFormat, ImageReader, RgbaImage, imageops};

use crate::ui::emoji::premultiply;

/// `IMAGE_ATTACHMENT_MAX_EDGE`.
const MAX_EDGE: u32 = 2_000;
/// `MAX_COMPRESSIBLE_SOURCE_BYTES`.
const MAX_SOURCE_BYTES: usize = 50 * 1024 * 1024;
/// `QUALITY_STEPS`, for a JPEG: what is written here in PNG and WebP loses nothing.
const QUALITIES: [u8; 4] = [92, 85, 78, 68];
/// `FALLBACK_SCALE_STEPS`, after the whole size.
const SCALES: [f64; 3] = [1.0, 0.75, 0.55];

/// `compressImageToByteLimit`: what goes in place of the image `bytes`, and its type. None where they
/// go as they are: within the limits, animated or unreadable. They may still be over `max_bytes`.
///
/// An image that is too wide never goes as it is, even where the smaller picture weighs more: its
/// size is what stops a thread.
pub(super) fn reduced(bytes: &[u8], max_bytes: usize) -> Option<(&'static str, Vec<u8>)> {
    let reader = ImageReader::new(Cursor::new(bytes));
    let reader = reader.with_guessed_format().ok()?;
    let format = reader.format()?;
    let (width, height) = reader.into_dimensions().ok()?;
    let too_wide =
        matches!(format, ImageFormat::Png | ImageFormat::Jpeg) && width.max(height) > MAX_EDGE;
    let too_heavy = bytes.len() > max_bytes;
    if !(too_wide || too_heavy) || bytes.len() > MAX_SOURCE_BYTES || animated(format, bytes) {
        return None;
    }
    // Decoded, one image may take half a gigabyte: several dropped at once wait for each other.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    // A capture of a whole page is longer than what is drawn here: its weight alone counts.
    let (image, turned, profile) = super::read_pixels(bytes, u32::MAX)?;
    let mut image = fitted(drawable(image), MAX_EDGE);
    // Nothing written below says how a camera was held: the picture itself is turned.
    image.apply_orientation(turned);
    let profile = profile.filter(|profile| describes(profile, &image));
    let profile = profile.as_deref();
    if too_wide
        && let Some(smaller) = encoded(&image, format, profile, bytes.len().min(max_bytes))
        && smaller.len() <= max_bytes
    {
        return Some((format.to_mime_type(), smaller));
    }
    // T3 writes a WebP that loses a little, which nothing here writes. A JPEG holds no transparency.
    let format = if image.color().has_alpha() {
        ImageFormat::WebP
    } else {
        ImageFormat::Jpeg
    };
    let edge = f64::from(image.width().max(image.height()));
    SCALES.iter().find_map(|scale| {
        let edge = (edge * scale).round().max(1.0) as u32;
        let smaller = encoded(&fitted(image.clone(), edge), format, profile, max_bytes)?;
        (smaller.len() <= max_bytes).then(|| (format.to_mime_type(), smaller))
    })
}

/// An image that moves would lose all but its first picture. A GIF comes here for its weight alone,
/// which no still one has.
fn animated(format: ImageFormat, bytes: &[u8]) -> bool {
    let bytes = Cursor::new(bytes);
    match format {
        ImageFormat::Gif => true,
        ImageFormat::Png => {
            PngDecoder::new(bytes).is_ok_and(|png| png.is_apng().is_ok_and(|moves| moves))
        }
        ImageFormat::WebP => WebPDecoder::new(bytes).is_ok_and(|webp| webp.has_animation()),
        _ => false,
    }
}

/// `image` in eight bits a channel, as a canvas holds it, without an alpha channel that says nothing.
fn drawable(image: DynamicImage) -> DynamicImage {
    match image.color().channel_count() {
        1 => image.into_luma8().into(),
        3 => image.into_rgb8().into(),
        _ => {
            let image = image.into_rgba8();
            if image.pixels().all(|pixel| pixel.0[3] == 255) {
                return DynamicImage::from(image).into_rgb8().into();
            }
            image.into()
        }
    }
}

/// `image`, its longest side brought down to `edge` (`fitImageAttachmentSize`).
fn fitted(mut image: DynamicImage, edge: u32) -> DynamicImage {
    let longest = image.width().max(image.height());
    if longest <= edge {
        return image;
    }
    let scale = f64::from(edge) / f64::from(longest);
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).clamp(1, edge);
    let (width, height) = (side(image.width()), side(image.height()));
    // Colors are weighed by their alpha, or what is invisible would show at the edges.
    if let Some(image) = image.as_mut_rgba8() {
        premultiply(image);
    }
    // The filter holds a row of the source for each one it makes, in floats: it starts from the
    // averages of a much larger image.
    if longest > 2 * edge {
        let (width, height) = (2 * width, 2 * height);
        image = image.thumbnail_exact(width.min(image.width()), height.min(image.height()));
    }
    image = image.resize_exact(width, height, imageops::FilterType::CatmullRom);
    if let Some(image) = image.as_mut_rgba8() {
        unpremultiply(image);
    }
    image
}

fn unpremultiply(image: &mut RgbaImage) {
    for pixel in image.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let whole = u32::from(a.max(1));
        let scale = |c: u8| ((u32::from(c) * 255 + whole / 2) / whole).min(255) as u8;
        pixel.0 = [scale(r), scale(g), scale(b), a];
    }
}

/// Whether the color `profile` is for the channels of `image`: that of a photo for the press is not,
/// once read in red, green and blue.
fn describes(profile: &[u8], image: &DynamicImage) -> bool {
    let channels: &[u8] = if image.color().has_color() {
        b"RGB "
    } else {
        b"GRAY"
    };
    // The header's "color space of data".
    profile.get(16..20) == Some(channels)
}

/// `image` in `format`: in the best quality that weighs no more than `wanted`, else the lightest.
fn encoded(
    image: &DynamicImage,
    format: ImageFormat,
    profile: Option<&[u8]>,
    wanted: usize,
) -> Option<Vec<u8>> {
    let tries = if format == ImageFormat::Jpeg {
        QUALITIES.len()
    } else {
        1
    };
    let mut lightest: Option<Vec<u8>> = None;
    for &quality in &QUALITIES[..tries] {
        let mut bytes = Vec::new();
        match format {
            ImageFormat::Jpeg => {
                let encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
                write(encoder, image, profile)
            }
            ImageFormat::Png => {
                let filter = FilterType::Adaptive;
                let encoder =
                    PngEncoder::new_with_quality(&mut bytes, CompressionType::Default, filter);
                write(encoder, image, profile)
            }
            _ => write(WebPEncoder::new_lossless(&mut bytes), image, profile),
        }
        .ok()?;
        if bytes.len() <= wanted {
            return Some(bytes);
        }
        if lightest.as_ref().is_none_or(|one| bytes.len() < one.len()) {
            lightest = Some(bytes);
        }
    }
    lightest
}

fn write(
    mut encoder: impl ImageEncoder,
    image: &DynamicImage,
    profile: Option<&[u8]>,
) -> image::ImageResult<()> {
    if let Some(profile) = profile {
        // Each of the three formats takes one.
        let _ = encoder.set_icc_profile(profile.to_vec());
    }
    image.write_with_encoder(encoder)
}

#[cfg(test)]
mod tests {
    use image::codecs::gif::GifEncoder;
    use image::metadata::Orientation;
    use image::{Frame, Rgb, RgbImage, Rgba};

    use super::super::{MAX_IMAGE_BYTES, Pixels, decode, read_pixels, sized_image};
    use super::*;

    /// A photo, red at the left and blue at the right, with grain that no format makes disappear.
    fn photo(width: u32, height: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, y| {
            let grain = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(1_597_334_677)) >> 28;
            let grain = grain as u8;
            if x < width / 2 {
                Rgb([200 + grain, grain, grain])
            } else {
                Rgb([grain, grain, 200 + grain])
            }
        })
    }

    fn read(bytes: &[u8]) -> Option<Pixels> {
        read_pixels(bytes, MAX_EDGE)
    }

    fn png(image: &DynamicImage) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).expect("a PNG");
        bytes.into_inner()
    }

    /// The notes of a camera held upright: its picture is to be turned by a quarter.
    const TURNED: [u8; 26] = [
        b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
    ];

    fn profile(space: &[u8; 4]) -> Vec<u8> {
        let mut profile = vec![7; 200];
        profile[16..20].copy_from_slice(space);
        profile
    }

    /// What a camera adds to a picture: a color profile, and how it was held.
    fn taken(image: &DynamicImage, profile: Option<Vec<u8>>, turned: bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 97);
        if let Some(profile) = profile {
            encoder.set_icc_profile(profile).expect("a profile");
        }
        if turned {
            encoder.set_exif_metadata(TURNED.to_vec()).expect("notes");
        }
        image.write_with_encoder(encoder).expect("a JPEG");
        bytes
    }

    fn jpeg(image: &DynamicImage, quality: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        let encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
        image.write_with_encoder(encoder).expect("a JPEG");
        bytes
    }

    #[test]
    fn a_large_photo_is_made_smaller_and_stays_upright() {
        let photo = DynamicImage::from(photo(2_600, 1_300));
        let bytes = taken(&photo, Some(profile(b"RGB ")), true);
        let (kind, smaller) = reduced(&bytes, MAX_IMAGE_BYTES).expect("a smaller one");
        assert_eq!(kind, "image/jpeg");
        assert!(smaller.len() < bytes.len());
        let (image, turned, kept) = read(&smaller).expect("an image");
        assert_eq!((image.width(), image.height()), (1_000, 2_000));
        assert_eq!(turned, Orientation::NoTransforms);
        assert_eq!(kept, Some(profile(b"RGB ")));
        // Its left is at the top.
        let image = image.into_rgb8();
        assert!(image.get_pixel(500, 300).0[0] > 150);
        assert!(image.get_pixel(500, 1_700).0[2] > 150);
        // The one that is not made smaller is shown upright too.
        let small = taken(&photo.crop_imm(1_200, 0, 200, 100), None, true);
        assert_eq!(reduced(&small, MAX_IMAGE_BYTES), None);
        let shown = decode(&small).expect("a preview");
        assert_eq!(shown.dimensions(), (100, 200));
        assert!(shown.get_pixel(50, 20).0[0] > 150);
    }

    #[test]
    fn a_profile_for_other_channels_is_not_kept() {
        let photo = DynamicImage::from(photo(2_400, 40));
        let bytes = taken(&photo, Some(profile(b"CMYK")), false);
        let (_, smaller) = reduced(&bytes, MAX_IMAGE_BYTES).expect("a smaller one");
        assert_eq!(read(&smaller).expect("an image").2, None);
    }

    #[test]
    fn transparency_is_kept() {
        // Programs write what is invisible in black or in white: neither may show at the edges.
        for nothing in [[0, 0, 0, 0], [255, 255, 255, 0]] {
            red_beside(nothing);
        }
    }

    /// A picture half red, half `nothing`, made smaller.
    fn red_beside(nothing: [u8; 4]) {
        let image = RgbaImage::from_fn(4_400, 64, |x, _| {
            if x < 2_201 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba(nothing)
            }
        });
        // Not the smallest that PNG can do, or nothing would be smaller.
        let mut bytes = Vec::new();
        let raw = CompressionType::Uncompressed;
        let encoder = PngEncoder::new_with_quality(&mut bytes, raw, FilterType::NoFilter);
        image.write_with_encoder(encoder).expect("a PNG");
        let (kind, smaller) = reduced(&bytes, MAX_IMAGE_BYTES).expect("a smaller one");
        assert_eq!(kind, "image/png");
        let image = read(&smaller).expect("an image").0;
        assert_eq!((image.width(), image.height()), (2_000, 29));
        let image = image.as_rgba8().expect("a transparent one");
        assert_eq!(image.get_pixel(100, 10).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(1_900, 10).0[3], 0);
        let edge: Vec<_> = image
            .pixels()
            .filter(|p| !matches!(p.0[3], 0 | 255))
            .collect();
        assert!(!edge.is_empty());
        for pixel in edge {
            assert_eq!(pixel.0[..3], [255, 0, 0], "a fringe of {nothing:?}");
        }
    }

    #[test]
    fn what_is_within_the_limits_or_cannot_be_read_goes_as_it_is() {
        let small = png(&photo(300, 200).into());
        let mut wide = Cursor::new(Vec::new());
        let photo = DynamicImage::from(photo(2_600, 40));
        photo
            .write_to(&mut wide, ImageFormat::WebP)
            .expect("a WebP");
        let mut cut = png(&photo);
        cut.truncate(cut.len() / 2);
        for bytes in [
            &small,
            // T3 redraws a PNG and a JPEG alone for their size.
            wide.get_ref(),
            &cut,
            &Vec::new(),
            &b"\x89PNG\r\n\x1a\n".to_vec(),
            &b"<svg xmlns='http://www.w3.org/2000/svg' width='9000' height='9'/>".to_vec(),
        ] {
            assert_eq!(reduced(bytes, MAX_IMAGE_BYTES), None);
        }
    }

    /// A picture of a quality lower than any tried, or drawn in few colors, weighs less than its
    /// reduction: its size is what an agent refuses.
    #[test]
    fn a_wide_image_goes_smaller_even_where_that_weighs_more() {
        let photo = DynamicImage::from(photo(2_010, 100));
        let weights = |original: &[u8]| {
            let (image, ..) = read_pixels(original, 2_010).expect("an image");
            let image = fitted(image, MAX_EDGE);
            QUALITIES.map(|quality| jpeg(&image, quality).len())
        };
        let original = jpeg(&photo, 10);
        let (kind, smaller) = reduced(&original, MAX_IMAGE_BYTES).expect("a smaller one");
        assert_eq!(kind, "image/jpeg");
        assert!(smaller.len() > original.len());
        assert_eq!(read(&smaller).expect("an image").0.width(), 2_000);
        // The lightest of those tried.
        assert_eq!(Some(&smaller.len()), weights(&original).iter().min());
        // Where even that one is over the limit, it is made smaller still.
        let (_, less) = reduced(&original, smaller.len() - 1).expect("a smaller one");
        assert_eq!(read(&less).expect("an image").0.width(), 1_500);
        // Of a quality among those tried, it goes in the best one that is lighter.
        let original = jpeg(&photo, 80);
        let (_, smaller) = reduced(&original, MAX_IMAGE_BYTES).expect("a smaller one");
        let weights = weights(&original);
        let best = weights.iter().find(|weight| **weight <= original.len());
        assert_eq!(Some(&smaller.len()), best);
        assert!(smaller.len() < weights[0] && smaller.len() > weights[3]);

        // A screen of text: two colors, of which the reduction makes many.
        let text = image::GrayImage::from_fn(2_400, 1_200, |x, y| {
            let on = (x / 3 + (y / 24) * 7) % 5 == 0 && y % 24 < 14;
            image::Luma([if on { 230 } else { 20 }])
        });
        let mut original = Vec::new();
        let (best, filter) = (CompressionType::Best, FilterType::Adaptive);
        let encoder = PngEncoder::new_with_quality(&mut original, best, filter);
        text.write_with_encoder(encoder).expect("a PNG");
        let (kind, smaller) = reduced(&original, MAX_IMAGE_BYTES).expect("a smaller one");
        assert_eq!(kind, "image/png");
        assert!(smaller.len() > original.len());
        let image = read(&smaller).expect("an image").0;
        assert_eq!((image.width(), image.height()), (2_000, 1_000));
    }

    /// A lower quality may weigh more.
    #[test]
    fn of_the_qualities_tried_the_lightest_is_kept() {
        // Found by trying noise.
        let grains: [[u8; 8]; 8] = [
            [7, 2, 9, 1, 1, 2, 8, 0],
            [2, 2, 4, 0, 4, 11, 1, 8],
            [3, 1, 6, 7, 7, 4, 11, 0],
            [11, 6, 8, 5, 5, 9, 1, 9],
            [7, 8, 10, 7, 1, 9, 3, 10],
            [6, 3, 0, 3, 1, 6, 9, 4],
            [7, 5, 5, 1, 2, 6, 7, 7],
            [8, 4, 4, 6, 0, 5, 3, 5],
        ];
        let grain = |x: u32, y: u32| image::Luma([128 + grains[y as usize][x as usize]]);
        let grains = image::GrayImage::from_fn(8, 8, grain);
        let grains = DynamicImage::from(grains);
        let weights = QUALITIES.map(|quality| jpeg(&grains, quality).len());
        let kept = encoded(&grains, ImageFormat::Jpeg, None, 0).expect("a JPEG");
        assert_eq!(Some(&kept.len()), weights.iter().min());
        assert!(kept.len() < weights[3], "{weights:?}");
    }

    /// The capture of a page, longer than any picture drawn here.
    #[test]
    fn a_very_long_capture_is_made_smaller() {
        let long = DynamicImage::from(photo(400, 17_000));
        for bytes in [png(&long), jpeg(&long, 90)] {
            assert!(decode(&bytes).is_none());
            let (_, smaller) = reduced(&bytes, MAX_IMAGE_BYTES).expect("a smaller one");
            let image = read(&smaller).expect("an image").0;
            assert_eq!((image.width(), image.height()), (47, 2_000));
        }
        // What would take more memory than any image may is not read, whatever its sides.
        let mut bomb = png(&DynamicImage::new_luma8(3_000, 1));
        bomb[16..20].copy_from_slice(&1_000_000_u32.to_be_bytes());
        bomb[20..24].copy_from_slice(&1_000_000_u32.to_be_bytes());
        let check = crc32(&bomb[12..29]).to_be_bytes();
        bomb[29..33].copy_from_slice(&check);
        assert_eq!(reduced(&bomb, MAX_IMAGE_BYTES), None);
    }

    #[test]
    fn what_weighs_too_much_is_written_again_until_it_fits() {
        let photo = DynamicImage::from(photo(900, 700));
        let bytes = png(&photo);
        // Opaque, it becomes a JPEG, smaller still where the quality is not enough.
        let (kind, smaller) = reduced(&bytes, 400_000).expect("a JPEG");
        assert_eq!(kind, "image/jpeg");
        assert!(smaller.len() <= 400_000);
        assert_eq!(read(&smaller).expect("an image").0.width(), 900);
        let least = jpeg(&photo, 68).len();
        let (_, smaller) = reduced(&bytes, least - 1).expect("a smaller JPEG");
        assert_eq!(read(&smaller).expect("an image").0.width(), 675);
        // Transparent, it stays so.
        let mut clear = photo.to_rgba8();
        clear.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
        let bytes = png(&clear.into());
        let (kind, smaller) = reduced(&bytes, bytes.len() * 2 / 3).expect("a WebP");
        assert_eq!(kind, "image/webp");
        assert!(read(&smaller).expect("an image").0.color().has_alpha());
        // Where nothing fits, the caller is told.
        assert_eq!(reduced(&bytes, 200), None);
    }

    /// The names say what the bytes are.
    #[test]
    fn a_new_type_has_a_new_name() {
        let photo = DynamicImage::from(photo(2_400, 40));
        let (bytes, sent) = (jpeg(&photo, 97), png(&photo.crop_imm(0, 0, 9, 9)));
        // A JPEG under another name.
        let (name, kind, _) = sized_image("shot.v2.png", "image/png", bytes.clone());
        assert_eq!((&*name, &*kind), ("shot.v2.jpg", "image/jpeg"));
        let long = format!("{}.png", "n".repeat(251));
        let (name, ..) = sized_image(&long, "image/png", bytes.clone());
        assert_eq!(name.len(), 254);
        assert_eq!(sized_image(".png", "image/png", bytes).0, ".png.jpg");
        let (name, kind, same) = sized_image("a.png", "image/png", sent.clone());
        assert_eq!((&*name, &*kind, same), ("a.png", "image/png", sent));
    }

    /// Those that move are left whole: only their first picture would remain.
    #[test]
    fn what_moves_is_left_whole() {
        // An animation is said by a chunk before the pixels.
        let still = png(&photo(2_600, 20).into());
        assert!(reduced(&still, MAX_IMAGE_BYTES).is_some());
        let control = [0, 0, 0, 2, 0, 0, 0, 0];
        let mut chunk = [&b"acTL"[..], &control].concat();
        let check = crc32(&chunk);
        chunk.splice(0..0, 8_u32.to_be_bytes());
        chunk.extend(check.to_be_bytes());
        let mut moving = still;
        moving.splice(33..33, chunk);
        assert_eq!(reduced(&moving, MAX_IMAGE_BYTES), None);

        let photo = DynamicImage::from(photo(200, 200));
        let mut gif = Vec::new();
        let frames = [photo.clone(), photo.fliph()].map(|picture| Frame::new(picture.to_rgba8()));
        let written = GifEncoder::new(&mut gif).encode_frames(frames);
        written.expect("a GIF");
        // Under a limit that its first picture alone would meet.
        let still = png(&photo);
        let limit = still.len().min(gif.len()) - 1;
        assert!(reduced(&still, limit).is_some());
        assert_eq!(reduced(&gif, limit), None);
    }

    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(u32::MAX, |mut check, byte| {
            check ^= u32::from(*byte);
            for _ in 0..8 {
                check = (check >> 1) ^ (0xEDB8_8320 & (check & 1).wrapping_neg());
            }
            check
        })
    }
}
