//! Image attachments of user messages (`UserTimelineRow` in
//! `chat/MessagesTimeline.tsx`, `selectMessageImageResources` in
//! `session-logic.ts`): `assets.createUrl` with an `attachment` resource
//! issues a signed URL, fetched (HTTP or HTTPS) on a background thread like the
//! project favicons, then decoded and drawn cropped to its cell
//! (`object-cover`), downscaled on the CPU to the drawn pixel size (off the
//! UI thread for large images).
//! The preview opens in `lightbox`.
//!
//! Also the composer's images (`addComposerAttachments`): pasted from the
//! clipboard (read with `wl-paste`, or `xclip` on X11, since egui only
//! pastes text), dropped, or picked with the attach button (the desktop
//! portal's file chooser), made smaller where they are large (`reduce`), and
//! sent inline as data URLs. A dropped folder is not read: the prompt gets a
//! link to it.
//!
//! Other files (`ChatFileAttachment`) are uploaded when attached, as
//! upstream's `attachmentUploadQueue.ts` does: `attachments.createUploadUrl`,
//! then a POST of the bytes to the signed URL, and sent as `file`
//! attachments the agent reads by path. Their chips are Pluto's own drawing,
//! and one that failed uploads again at a click; upstream's upload progress and
//! file viewer are not ported.
//!
//! A file of a message that was sent goes to another message as a copy
//! (`sent_file`): read from the server, then uploaded in the same way.

mod incoming;
mod reduce;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::{self, CornerRadius, Rect, TextureHandle, Ui, Vec2};
use serde_json::{Value, json};

use crate::app::App;
use crate::commands::rename_attachment;
use crate::http::{GetError, get as http_get};
use crate::ui::emoji::premultiply;

#[cfg(test)]
pub(crate) use incoming::joined;
pub(crate) use incoming::{Incoming, expected, files_being_read, join, read_so_far, take_back};

#[derive(Clone)]
enum Loaded {
    Pending,
    Missing,
    /// The rule for what loads without a click said no (ADR-0022); a click
    /// may still load it.
    Refused,
    Image(Arc<image::RgbaImage>),
}

/// Decoded images by attachment id.
fn cache() -> &'static Mutex<HashMap<String, Loaded>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Loaded>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Where each loaded image came from (signed, direct or `data:` URL), its
/// pixel size when the server reported it, and a local file holding it.
#[derive(Default)]
struct Origins {
    urls: HashMap<String, String>,
    sizes: HashMap<String, (u32, u32)>,
    files: HashMap<String, std::path::PathBuf>,
}

fn origins() -> &'static Mutex<Origins> {
    static ORIGINS: OnceLock<Mutex<Origins>> = OnceLock::new();
    ORIGINS.get_or_init(Default::default)
}

/// A cached image's load state; None until something asked for it.
pub(crate) enum MediaState {
    Loading,
    Failed,
    /// Not loaded by itself: it waits for the owner's click.
    Refused,
    Ready(Arc<image::RgbaImage>),
}

pub(crate) fn media_state(key: &str) -> Option<MediaState> {
    cache().lock().ok()?.get(key).map(|loaded| match loaded {
        Loaded::Pending => MediaState::Loading,
        Loaded::Missing => MediaState::Failed,
        Loaded::Refused => MediaState::Refused,
        Loaded::Image(image) => MediaState::Ready(image.clone()),
    })
}

pub(crate) fn cached_image(key: &str) -> Option<Arc<image::RgbaImage>> {
    match media_state(key)? {
        MediaState::Ready(image) => Some(image),
        _ => None,
    }
}

/// The decoded images kept at most (their RGBA bytes): past it, the least
/// recently stored go, and come back from their source when shown again.
const IMAGE_BUDGET: usize = 384 * 1024 * 1024;

/// Stores a load's outcome; decoded images count against the budget.
fn store(key: String, state: Loaded) {
    static ORDER: Mutex<std::collections::VecDeque<(String, usize)>> =
        Mutex::new(std::collections::VecDeque::new());
    let Ok(mut cache) = cache().lock() else {
        return;
    };
    let size = match &state {
        Loaded::Image(image) => image.as_raw().len(),
        _ => 0,
    };
    cache.insert(key.clone(), state);
    if size == 0 {
        return;
    }
    let Ok(mut order) = ORDER.lock() else {
        return;
    };
    order.retain(|(k, _)| *k != key);
    order.push_back((key, size));
    let mut total: usize = order.iter().map(|(_, s)| s).sum();
    while total > IMAGE_BUDGET && order.len() > 1 {
        if let Some((old, old_size)) = order.pop_front() {
            cache.remove(&old);
            total -= old_size;
        }
    }
}

/// Marks an image as asked for, before its request goes out.
pub(crate) fn mark_loading(key: &str) {
    if let Ok(mut cache) = cache().lock() {
        cache.insert(key.to_owned(), Loaded::Pending);
    }
}

pub(crate) fn loaded_url(key: &str) -> Option<String> {
    origins().lock().ok()?.urls.get(key).cloned()
}

/// The pixel size the server read from the file header (`imageDimensions`).
pub(crate) fn image_size(key: &str) -> Option<(u32, u32)> {
    origins().lock().ok()?.sizes.get(key).copied()
}

pub(crate) fn local_file(key: &str) -> Option<std::path::PathBuf> {
    origins().lock().ok()?.files.get(key).cloned()
}

/// Who asks for a remote image: the client by itself, under ADR-0022's rule
/// for the answer's source hosts or ADR-0096's for a forge's own images, or
/// the owner, by a click.
pub(crate) enum Fetch {
    BySelf(Arc<HashSet<String>>),
    Forge(Arc<pluto_core::forge::Images>, Turn),
    Clicked,
}

/// One of the few images asked of the forges at once: a discussion may hold thousands.
pub(crate) struct Turn(());

static TURNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const TURNS_AT_ONCE: usize = 8;

impl Turn {
    /// `None` while they are all taken; the interface is drawn again as each ends.
    pub(crate) fn take() -> Option<Self> {
        use std::sync::atomic::Ordering::Relaxed;
        TURNS
            .try_update(Relaxed, Relaxed, |taken| {
                (taken < TURNS_AT_ONCE).then_some(taken + 1)
            })
            .ok()
            .map(|_| Self(()))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        TURNS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Whether the client may load `uri` by itself: a `data:` URL, or a remote
/// image `pluto_core::media::loads_by_itself` allows.
pub(crate) fn loads_by_itself(uri: &str, sources: &HashSet<String>) -> bool {
    uri.starts_with("data:")
        || pluto_core::media::remote_image_url(uri)
            .is_some_and(|url| pluto_core::media::loads_by_itself(&url, sources))
}

/// Loads an image the client can reach itself (`https:`, `//`, `data:`)
/// on a background thread; a remote one by itself only through
/// `http::try_get_public` and the rule at every redirect.
pub(crate) fn load_direct(key: &str, uri: &str, fetch: Fetch, ctx: &egui::Context) {
    mark_loading(key);
    let (key, uri, ctx) = (key.to_owned(), uri.to_owned(), ctx.clone());
    std::thread::spawn(move || {
        let bytes = if let Some(data) = uri.strip_prefix("data:") {
            // Its base64 is a third larger than the image.
            data.split_once(',')
                .filter(|(_, payload)| payload.len() <= MAX_DECODED_BYTES / 3 * 4 + 4)
                .and_then(|(meta, payload)| {
                    use base64::Engine;
                    meta.ends_with(";base64")
                        .then(|| {
                            base64::engine::general_purpose::STANDARD
                                .decode(payload.trim())
                                .ok()
                        })
                        .flatten()
                })
                .ok_or(GetError::Failed)
        } else {
            pluto_core::media::remote_image_url(&uri)
                .ok_or(GetError::Failed)
                .and_then(|url| match &fetch {
                    Fetch::BySelf(sources) => crate::http::try_get_public(&url, |hop| {
                        pluto_core::media::loads_by_itself(hop, sources)
                    }),
                    Fetch::Forge(images, _) => images.fetch(&url),
                    Fetch::Clicked => http_get(&url).ok_or(GetError::Failed),
                })
        };
        let state = match bytes {
            Ok(bytes) => {
                decode(&bytes).map_or(Loaded::Missing, |image| Loaded::Image(Arc::new(image)))
            }
            Err(GetError::Refused) => Loaded::Refused,
            Err(GetError::Failed) => Loaded::Missing,
        };
        if let Ok(mut origins) = origins().lock() {
            origins.urls.insert(key.clone(), uri);
        }
        store(key, state);
        // Its turn is free before the next frame asks for one.
        drop(fetch);
        ctx.request_repaint();
    });
}

/// The largest image file decoded (a markdown image, a download, a
/// `data:` URL).
const MAX_DECODED_BYTES: usize = pluto_core::media::MAX_IMAGE_BYTES;

/// Decodes image bytes (or an SVG, rasterized at its own size) into
/// premultiplied RGBA, the way up that its camera noted.
pub(crate) fn decode(bytes: &[u8]) -> Option<image::RgbaImage> {
    // An image this large (or a decompression bomb) is not drawn.
    if bytes.len() > MAX_DECODED_BYTES {
        return None;
    }
    let Some((mut decoded, turned, _)) = read_pixels(bytes, MAX_DECODED_SIDE) else {
        return rasterize_svg(bytes);
    };
    decoded.apply_orientation(turned);
    let mut image = decoded.into_rgba8();
    premultiply(&mut image);
    Some(image)
}

/// An image as its file holds it, how to turn it, and its color profile.
type Pixels = (
    image::DynamicImage,
    image::metadata::Orientation,
    Option<Vec<u8>>,
);

/// Reads an image of at most `longest` pixels a side. A decompression bomb is not read.
fn read_pixels(bytes: &[u8], longest: u32) -> Option<Pixels> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(longest);
    limits.max_image_height = Some(longest);
    limits.max_alloc = Some(MAX_DECODED_PIXELS_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > MAX_DECODED_PIXELS_BYTES {
        return None;
    }
    // Notes that cannot be read cost the picture nothing.
    let turned = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let profile = decoder.icc_profile().ok().flatten();
    let image = image::DynamicImage::from_decoder(decoder).ok()?;
    Some((image, turned, profile))
}

/// The largest side and pixel buffer an image is decoded to.
const MAX_DECODED_SIDE: u32 = 16_384;
const MAX_DECODED_PIXELS_BYTES: u64 = 512 * 1024 * 1024;

/// An SVG at its own size, in premultiplied RGBA. Its size is only declared (70 bytes may ask for
/// 100,000 pixels a side), so it is refused past the limits a PNG meets.
fn rasterize_svg(bytes: &[u8]) -> Option<image::RgbaImage> {
    use resvg::{tiny_skia, usvg};
    let mut options = usvg::Options::default();
    // Its author would otherwise have this machine's own files drawn in it, by their paths.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let tree = usvg::Tree::from_data(bytes, &options).ok()?;
    let size = tree.size();
    let (width, height) = (size.width().round() as u32, size.height().round() as u32);
    let fits = width <= MAX_DECODED_SIDE
        && height <= MAX_DECODED_SIDE
        && u64::from(width) * u64::from(height) * 4 <= MAX_DECODED_PIXELS_BYTES;
    if !fits {
        return None;
    }
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(
            width as f32 / size.width(),
            height as f32 / size.height(),
        ),
        &mut pixmap.as_mut(),
    );
    image::RgbaImage::from_raw(width, height, pixmap.take())
}

/// `source` cropped to `aspect` (width / height) around its center, then
/// resized to `width`x`height` pixels (`object-cover`).
fn cover(source: &image::RgbaImage, width: u32, height: u32) -> image::RgbaImage {
    let (sw, sh) = (source.width() as f32, source.height() as f32);
    let aspect = width as f32 / height as f32;
    let (cw, ch) = if sw / sh > aspect {
        (sh * aspect, sh)
    } else {
        (sw, sw / aspect)
    };
    let x = ((sw - cw) / 2.0).round() as u32;
    let y = ((sh - ch) / 2.0).round() as u32;
    let cropped = image::imageops::crop_imm(
        source,
        x,
        y,
        (cw.round() as u32).max(1),
        (ch.round() as u32).max(1),
    )
    .to_image();
    image::imageops::resize(
        &cropped,
        width.max(1),
        height.max(1),
        image::imageops::FilterType::Triangle,
    )
}

type SizeKey = (String, u32, u32);

enum Sized {
    Ready(TextureHandle, std::time::Instant),
    Pending,
}

#[derive(Default)]
struct Textures {
    sizes: HashMap<SizeKey, Sized>,
    /// Images resized off the UI thread, waiting for upload.
    done: Arc<Mutex<Vec<(SizeKey, image::RgbaImage)>>>,
}

/// `width`x`height` scaled down, its aspect kept, so that neither side passes the GPU's
/// largest texture: uploading a larger one panics in wgpu.
fn within_texture_limit(width: u32, height: u32, max_side: usize) -> (u32, u32) {
    let max_side = u32::try_from(max_side).unwrap_or(u32::MAX);
    let longest = width.max(height);
    if longest <= max_side {
        return (width, height);
    }
    let scale = |side: u32| (u64::from(side) * u64::from(max_side) / u64::from(longest)) as u32;
    (scale(width).max(1), scale(height).max(1))
}

/// A texture of `key` at `width`x`height` pixels, made once per size by
/// `make` from `source`. Large sources are resized on a background thread
/// (a 12-megapixel screenshot takes tens of milliseconds): meanwhile
/// another size of the same key stands in, else nothing. Sizes unused for a
/// minute are dropped.
pub(crate) fn sized_texture(
    ui: &Ui,
    key: &str,
    width: u32,
    height: u32,
    source: &Arc<image::RgbaImage>,
    make: fn(&image::RgbaImage, u32, u32) -> image::RgbaImage,
) -> Option<TextureHandle> {
    const INLINE_PIXELS: u64 = 512 * 512;
    let max_side = ui.ctx().input(|input| input.max_texture_side);
    let (width, height) = within_texture_limit(width, height, max_side);
    const IDLE: std::time::Duration = std::time::Duration::from_secs(60);
    static TEXTURES: OnceLock<Mutex<Textures>> = OnceLock::new();
    let mut textures = TEXTURES.get_or_init(Default::default).lock().ok()?;
    let now = std::time::Instant::now();
    let upload = |key: &SizeKey, image: &image::RgbaImage| {
        ui.ctx().load_texture(
            format!("sized:{}:{}x{}", key.0, key.1, key.2),
            egui::ColorImage::from_rgba_premultiplied(
                [image.width() as usize, image.height() as usize],
                image.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        )
    };
    let done = std::mem::take(&mut *textures.done.lock().ok()?);
    for (size, image) in done {
        let texture = upload(&size, &image);
        textures.sizes.insert(size, Sized::Ready(texture, now));
    }
    let size = (key.to_owned(), width, height);
    if let Some(Sized::Ready(texture, used)) = textures.sizes.get_mut(&size) {
        *used = now;
        return Some(texture.clone());
    }
    if !textures.sizes.contains_key(&size) {
        textures.sizes.retain(|_, sized| match sized {
            Sized::Ready(_, used) => now.duration_since(*used) < IDLE,
            Sized::Pending => true,
        });
        let pixels = u64::from(source.width()) * u64::from(source.height());
        if pixels <= INLINE_PIXELS {
            let texture = upload(&size, &make(source, width, height));
            textures
                .sizes
                .insert(size, Sized::Ready(texture.clone(), now));
            return Some(texture);
        }
        textures.sizes.insert(size.clone(), Sized::Pending);
        let (source, done, ctx) = (source.clone(), textures.done.clone(), ui.ctx().clone());
        std::thread::spawn(move || {
            let image = make(&source, width, height);
            if let Ok(mut done) = done.lock() {
                done.push((size, image));
            }
            ctx.request_repaint();
        });
    }
    // Another size of the image, scaled, until this one is ready.
    textures
        .sizes
        .iter()
        .filter(|((other, ..), _)| other == key)
        .filter_map(|((_, w, h), sized)| match sized {
            Sized::Ready(texture, _) => Some((w.abs_diff(width) + h.abs_diff(height), texture)),
            Sized::Pending => None,
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, texture)| texture.clone())
}

/// Paints `image` into `rect`, cropped to fill it, with rounded corners.
pub(crate) fn paint_cover(
    ui: &Ui,
    rect: Rect,
    key: &str,
    image: &Arc<image::RgbaImage>,
    corner_radius: CornerRadius,
) {
    let ppp = ui.ctx().pixels_per_point();
    let width = (rect.width() * ppp).round() as u32;
    let height = (rect.height() * ppp).round() as u32;
    let Some(texture) = sized_texture(ui, key, width, height, image, cover) else {
        return;
    };
    egui::Image::new((texture.id(), rect.size()))
        .corner_radius(corner_radius)
        .paint_at(ui, rect);
}

/// Paints `image` fitted inside `rect` and centered (`object-contain`),
/// one texel per physical pixel.
pub(crate) fn paint_contain(
    ui: &Ui,
    rect: Rect,
    key: &str,
    image: &Arc<image::RgbaImage>,
    tint: egui::Color32,
) {
    let ppp = ui.ctx().pixels_per_point();
    let scale = (rect.width() / image.width().max(1) as f32)
        .min(rect.height() / image.height().max(1) as f32)
        * ppp;
    let width = ((image.width() as f32 * scale).round() as u32).max(1);
    let height = ((image.height() as f32 * scale).round() as u32).max(1);
    let Some(texture) = sized_texture(ui, key, width, height, image, |image, width, height| {
        image::imageops::resize(image, width, height, image::imageops::FilterType::Triangle)
    }) else {
        return;
    };
    let size = egui::vec2(width as f32, height as f32);
    let origin = rect.center().to_vec2() * ppp - size / 2.0;
    let min = egui::pos2(origin.x.round(), origin.y.round()) / ppp;
    egui::Image::new((texture.id(), size / ppp))
        .tint(tint)
        .paint_at(ui, Rect::from_min_size(min, size / ppp));
}

/// Decode a discovered native-thread image on a background thread. Its key
/// changes when Codex finishes writing it, so a partial write can retry.
pub(crate) fn generated_image(
    generated: &crate::generated_images::GeneratedImage,
    ctx: &egui::Context,
) -> Option<Arc<image::RgbaImage>> {
    let key = generated.key();
    match cache().lock().ok()?.get(&key) {
        Some(Loaded::Image(image)) => return Some(image.clone()),
        Some(_) => return None,
        None => {}
    }
    cache().lock().ok()?.insert(key.clone(), Loaded::Pending);
    let path = generated.path.clone();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let found = std::fs::read(&path).ok();
        if let Ok(mut origins) = origins().lock() {
            origins.files.insert(key.clone(), path);
        }
        let state = found
            .and_then(|bytes| decode(&bytes))
            .map_or(Loaded::Missing, |image| Loaded::Image(Arc::new(image)));
        store(key, state);
        ctx.request_repaint();
    });
    None
}

/// The message's image attachments (`isImageAttachment`).
pub(crate) fn images(attachments: &[Value]) -> Vec<&Value> {
    attachments
        .iter()
        .filter(|a| a["type"] == "image")
        .collect()
}

/// The size of the images grid at most `max_width` wide: two columns of
/// 4:3 cells (`grid max-w-[210px] grid-cols-2 gap-2`, `aspect-[4/3]`).
pub(crate) fn grid_size(count: usize, max_width: f32) -> (f32, Vec2) {
    let width = max_width.min(210.0);
    let cell = Vec2::new((width - 8.0) / 2.0, (width - 8.0) / 2.0 * 3.0 / 4.0);
    let rows = count.div_ceil(2) as f32;
    (rows * cell.y + (rows - 1.0).max(0.0) * 8.0, cell)
}

impl App {
    /// The attachment's decoded image, asking for it the first time.
    pub(crate) fn attachment_image(&mut self, attachment: &Value) -> Option<Arc<image::RgbaImage>> {
        let id = attachment["id"].as_str()?;
        let known = cache().lock().ok()?.get(id).cloned();
        match known {
            Some(Loaded::Image(image)) => Some(image),
            Some(_) => None,
            None => {
                cache().lock().ok()?.insert(id.to_owned(), Loaded::Pending);
                self.send_request(
                    format!("attachment:{id}"),
                    "assets.createUrl",
                    attachment_resource(id),
                );
                None
            }
        }
    }

    /// The address that the server signed, which it gives relative to its own.
    fn signed_url(&self, signed: &Value) -> Option<url::Url> {
        let server = url::Url::parse(self.connect.server.trim()).ok()?;
        server.join(signed["relativeUrl"].as_str()?).ok()
    }

    /// The signed URL of an attachment: fetch and decode it off the UI thread.
    pub(crate) fn attachment_url(
        &mut self,
        id: &str,
        result: Result<Value, String>,
        ctx: &egui::Context,
    ) {
        if let (Ok(r), Ok(mut origins)) = (&result, origins().lock())
            && let (Some(width), Some(height)) = (
                r["imageDimensions"]["width"].as_u64(),
                r["imageDimensions"]["height"].as_u64(),
            )
        {
            origins
                .sizes
                .insert(id.to_owned(), (width as u32, height as u32));
        }
        let url = result.ok().and_then(|signed| self.signed_url(&signed));
        let Some(url) = url else {
            store(id.to_owned(), Loaded::Missing);
            return;
        };
        if let Ok(mut origins) = origins().lock() {
            origins.urls.insert(id.to_owned(), url.to_string());
        }
        let id = id.to_owned();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let state = http_get(&url)
                .and_then(|bytes| decode(&bytes))
                .map_or(Loaded::Missing, |image| Loaded::Image(Arc::new(image)));
            store(id, state);
            ctx.request_repaint();
        });
    }
}

/// `PROVIDER_SEND_TURN_SUPPORTED_IMAGE_MIME_TYPES`.
const SUPPORTED_IMAGE_TYPES: [&str; 4] = ["image/gif", "image/jpeg", "image/png", "image/webp"];
/// `PROVIDER_SEND_TURN_MAX_IMAGE_BYTES`.
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// `PROVIDER_SEND_TURN_MAX_ATTACHMENTS`.
pub(crate) const MAX_ATTACHMENTS: usize = 100;

/// An image attached to the composer (`ComposerImageAttachment`).
#[derive(Clone)]
pub(crate) struct ComposerImage {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) mime_type: String,
    pub(crate) bytes: Arc<Vec<u8>>,
    pub(crate) preview: Arc<image::RgbaImage>,
}

/// Uploads at once: those of a full composer on each side. One whose disk no longer answers, or whose
/// server, keeps its thread.
const MAX_UPLOADS: usize = 2 * MAX_ATTACHMENTS;
/// `PROVIDER_SEND_TURN_MAX_FILE_BYTES`.
const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// A file attached to the composer (`ComposerFileAttachment`): uploaded to
/// the server as soon as it is attached, sent as a `file` attachment the
/// agent reads by path.
#[derive(Clone)]
pub(crate) struct ComposerFile {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) mime_type: String,
    pub(crate) size: u64,
    pub(crate) source: FileSource,
    /// `None` while uploading; the stored attachment id, or why it failed.
    pub(crate) upload: Option<Result<String, String>>,
}

/// Where a file's bytes are read from for its upload, the one time they are needed.
#[derive(Clone)]
pub(crate) enum FileSource {
    /// A file the owner picked or dropped.
    Disk(std::path::PathBuf),
    /// A large paste, kept in memory: written to a temporary file it would wait on the disk on
    /// the interface's thread and stay there, readable by the machine's other users.
    Pasted(Arc<[u8]>),
    /// A file of a message that was sent, which the server has.
    Sent {
        /// The attachment's id there.
        attachment: String,
        /// It is uploaded as an image, which the agent sees.
        image: bool,
        /// Where to read it, once the server said.
        url: Option<url::Url>,
    },
}

impl FileSource {
    /// What a saved draft keeps of a sent file, null for another: the server refuses the copy under
    /// another `type` than it was announced with, and the contexts name the file by its old id.
    pub(crate) fn saved_copy(&self) -> Value {
        match self {
            FileSource::Sent {
                attachment, image, ..
            } => json!({"attachmentId": attachment, "image": image}),
            _ => Value::Null,
        }
    }

    pub(crate) fn read_copy(saved: &Value) -> Option<Self> {
        Some(FileSource::Sent {
            attachment: saved["attachmentId"].as_str()?.to_owned(),
            image: saved["image"].as_bool().unwrap_or_default(),
            url: None,
        })
    }

    /// The attachment that it copies.
    fn copied(&self) -> Option<&str> {
        match self {
            FileSource::Sent { attachment, .. } => Some(attachment),
            _ => None,
        }
    }
}

impl ComposerFile {
    /// The attachment's `type`.
    pub(crate) fn kind(&self) -> &'static str {
        match self.source {
            FileSource::Sent { image: true, .. } => "image",
            _ => "file",
        }
    }

    /// The next request of its upload: where to read it when only the server has it, then where to
    /// send it.
    pub(crate) fn next_request(&self) -> (String, &'static str, Value) {
        if let FileSource::Sent {
            attachment,
            url: None,
            ..
        } = &self.source
        {
            let key = format!("{SENT_FILE}{}", self.id);
            return (key, "assets.createUrl", attachment_resource(attachment));
        }
        (
            format!("{FILE_UPLOAD}{}", self.id),
            "attachments.createUploadUrl",
            json!({"type": self.kind(), "name": self.name, "mimeType": self.mime_type,
                "sizeBytes": self.size}),
        )
    }
}

/// `assets.createUrl`'s input for the attachment `id`.
fn attachment_resource(id: &str) -> Value {
    json!({"resource": {"_tag": "attachment", "attachmentId": id}})
}

/// `attachment` of a message that was sent, to upload again for another message: the server
/// deletes a file with any thread that names it, so two must not name the same one. None for what
/// goes as it is: an upload that no thread has taken, and what this client does not know.
pub(crate) fn sent_file(attachment: &Value) -> Option<Result<ComposerFile, String>> {
    let id = attachment["id"].as_str().filter(|id| !is_upload(id))?;
    let image = match attachment["type"].as_str()? {
        "image" => true,
        "file" => false,
        _ => return None,
    };
    let mime = attachment["mimeType"].as_str().unwrap_or_default();
    let mime = mime.to_ascii_lowercase();
    let source = FileSource::Sent {
        attachment: id.to_owned(),
        // Another image is taken as a file only.
        image: image && SUPPORTED_IMAGE_TYPES.contains(&mime.as_str()),
        url: None,
    };
    // The server holds `sizeBytes` at the cap, for clients that know no larger file.
    let full = attachment["fullSizeBytes"].as_u64();
    let size = full.or_else(|| attachment["sizeBytes"].as_u64());
    let name = attachment["name"].as_str().unwrap_or("file");
    let file = attachable_file(name, size.unwrap_or_default(), source);
    Some(file.map(|file| ComposerFile {
        mime_type: mime,
        ..file
    }))
}

/// Whether the attachment `id` is an upload that no thread has taken: `pending-` and a UUID, where
/// a thread's file has the thread's id.
fn is_upload(id: &str) -> bool {
    let unique = id.strip_prefix("pending-").and_then(|id| id.get(..36));
    unique.is_some_and(|unique| uuid::Uuid::try_parse(unique).is_ok())
}

/// The bytes of a sent file, whole.
fn read_sent(url: Option<url::Url>, size: u64) -> Result<Vec<u8>, String> {
    let url = url.ok_or(NO_ADDRESS)?;
    let bytes = crate::http::get_with_headers(&url, "")?;
    if bytes.len() as u64 != size {
        let got = bytes.len();
        return Err(format!("The server gave {got} bytes of it, not {size}."));
    }
    Ok(bytes)
}

/// Why no more files join a message.
fn too_many() -> String {
    format!("You can attach up to {MAX_ATTACHMENTS} files per message.")
}

/// What an attach brought: an image shown inline, any other file, or a folder's path, for the prompt
/// to link to.
pub(crate) enum Attached {
    Image(ComposerImage),
    File(ComposerFile),
    Folder(String),
}

/// The key of a request for a file's upload address, before the file's id.
pub(crate) const FILE_UPLOAD: &str = "file-upload:";
/// That of a request for the address of a file that was sent.
pub(crate) const SENT_FILE: &str = "sent-file:";
/// That of an upload's deletion, before the attachment's id.
const FILE_DELETE: &str = "file-delete:";
const NO_ADDRESS: &str = "The server gave no address for it.";

/// A finished file upload: the file's id, the stored attachment's, and why it
/// failed if it did.
type Uploaded = (String, String, Result<(), String>);
pub(crate) type Uploads = Arc<Mutex<Vec<Uploaded>>>;

/// A file's mime type, by extension; `application/octet-stream` otherwise.
fn file_mime(name: &str) -> &'static str {
    let extension = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    match extension.as_str() {
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "tsv" => "text/tab-separated-values",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "yaml" | "yml" => "application/yaml",
        "rtf" => "application/rtf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        "epub" => "application/epub+zip",
        "zip" => "application/zip",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        _ => "application/octet-stream",
    }
}

/// A file for the composer: any readable, non-empty file within the cap.
fn composer_file(name: &str, path: &std::path::Path) -> Result<ComposerFile, String> {
    let size = std::fs::metadata(path)
        .map_err(|_| format!("'{name}' could not be read."))?
        .len();
    attachable_file(name, size, FileSource::Disk(path.to_owned()))
}

/// Why a file of `size` bytes is too large to attach.
pub(crate) fn size_refusal(name: &str, size: u64) -> Option<String> {
    (size > MAX_FILE_BYTES).then(|| format!("'{name}' is too large to attach (50 MB at most)."))
}

/// A file for the composer, if its size is within the cap and not zero.
fn attachable_file(name: &str, size: u64, source: FileSource) -> Result<ComposerFile, String> {
    if size == 0 {
        return Err(format!("'{name}' is empty."));
    }
    if let Some(refusal) = size_refusal(name, size) {
        return Err(refusal);
    }
    Ok(ComposerFile {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.to_owned(),
        mime_type: file_mime(name).to_owned(),
        size,
        source,
        upload: None,
    })
}

/// "1.2 MB", "340 KB", "12 B".
pub(crate) fn format_size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.0} KB", bytes as f64 / 1_000.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.0),
    }
}

/// A file attachment's short type: its extension, else "File".
pub(crate) fn file_kind(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, extension)) if (1..=5).contains(&extension.len()) => extension.to_uppercase(),
        _ => "File".to_owned(),
    }
}

/// A file chip (`ComposerFileAttachmentChip`): the file's icon tile, its
/// name and a detail line.
pub(crate) const FILE_CHIP: Vec2 = Vec2::new(220.0, 52.0);

/// Paints a file chip. Gives where its icon is.
pub(crate) fn paint_file_chip(
    ui: &Ui,
    rect: Rect,
    name: &str,
    detail: &str,
    detail_color: egui::Color32,
) -> Rect {
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(12),
        crate::theme::background(),
        egui::Stroke::new(1.0, crate::theme::alpha(crate::theme::border(), 0.8)),
        egui::StrokeKind::Inside,
    );
    let tile = Rect::from_min_size(
        egui::Pos2::new(rect.left() + 8.0, rect.center().y - 18.0),
        Vec2::splat(36.0),
    );
    ui.painter().rect_filled(
        tile,
        egui::CornerRadius::same(8),
        crate::theme::alpha(crate::theme::primary(), 0.85),
    );
    crate::theme::paint_icon(ui, "file-text", tile, 18.0, egui::Color32::WHITE);
    let text_left = tile.right() + 10.0;
    let text_right = rect.right() - 28.0;
    crate::ui::widgets::text_in(
        ui,
        Rect::from_min_max(
            egui::Pos2::new(text_left, rect.top() + 7.0),
            egui::Pos2::new(text_right, rect.top() + 27.0),
        ),
        name,
        crate::theme::font(13.0, crate::theme::Weight::Medium),
        crate::theme::foreground(),
    );
    crate::ui::widgets::text_in(
        ui,
        Rect::from_min_max(
            egui::Pos2::new(text_left, rect.top() + 27.0),
            egui::Pos2::new(text_right, rect.bottom() - 7.0),
        ),
        detail,
        crate::theme::font(12.0, crate::theme::Weight::Regular),
        detail_color,
    );
    tile
}

/// The picture of an image that comes back from a sent message, over the icon of its chip: it was on
/// screen in the message.
pub(crate) fn paint_sent_image(ui: &Ui, icon: Rect, file: &ComposerFile) {
    if let Some(sent) = file.source.copied()
        && let Some(image) = cached_image(sent)
    {
        paint_cover(ui, icon, sent, &image, CornerRadius::same(8));
    }
}

/// The file chips' rows within `width`: chips per row and the block's size.
pub(crate) fn file_grid(count: usize, width: f32) -> (usize, Vec2) {
    if count == 0 {
        return (1, Vec2::ZERO);
    }
    let per_row = (((width + 8.0) / (FILE_CHIP.x + 8.0)).floor() as usize).max(1);
    let rows = count.div_ceil(per_row) as f32;
    let columns = count.min(per_row) as f32;
    (
        per_row,
        Vec2::new(
            columns * (FILE_CHIP.x + 8.0) - 8.0,
            rows * (FILE_CHIP.y + 8.0) - 8.0,
        ),
    )
}

/// The file attachments of a message.
pub(crate) fn files(attachments: &[Value]) -> Vec<&Value> {
    attachments.iter().filter(|a| a["type"] == "file").collect()
}

/// The supported image type of a file name, by extension.
fn mime_for_name(name: &str) -> Option<&'static str> {
    let extension = name.rsplit('.').next()?.to_lowercase();
    match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// An image made smaller where its size asks for it (`prepareImageForAttachment`): its name, its type
/// and its bytes, which can still be over the wire cap.
fn sized_image(name: &str, mime_type: &str, bytes: Vec<u8>) -> (String, String, Vec<u8>) {
    let Some((smaller_type, smaller)) = reduce::reduced(&bytes, MAX_IMAGE_BYTES) else {
        return (name.to_owned(), mime_type.to_owned(), bytes);
    };
    let name = if smaller_type == mime_type {
        name.to_owned()
    } else {
        // `fileNameForMimeType`: the server takes names of 255 characters.
        let stem = name.rsplit_once('.').map(|(stem, _)| stem);
        let stem = stem.filter(|stem| !stem.is_empty()).unwrap_or(name);
        let stem: String = stem.chars().take(250).collect();
        let extension = smaller_type.trim_start_matches("image/");
        format!("{stem}.{}", extension.replace("jpeg", "jpg"))
    };
    (name, smaller_type.to_owned(), smaller)
}

/// Checks and decodes an image for the composer (`addComposerAttachments`):
/// a supported type within the wire cap.
fn composer_image(name: &str, mime_type: &str, bytes: Vec<u8>) -> Result<ComposerImage, String> {
    if !SUPPORTED_IMAGE_TYPES.contains(&mime_type) {
        return Err(format!(
            "'{name}' is not a supported image type. Attach GIF, JPEG, PNG, or WebP images."
        ));
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!(
            "'{name}' is too large to attach, even after compression."
        ));
    }
    let mut preview =
        decode(&bytes).ok_or_else(|| format!("'{name}' could not be read as an image."))?;
    // The thumbnail never needs more than a few hundred pixels.
    if preview.width().max(preview.height()) > 256 {
        let scale = 256.0 / preview.width().max(preview.height()) as f32;
        preview = image::imageops::resize(
            &preview,
            ((preview.width() as f32 * scale).round() as u32).max(1),
            ((preview.height() as f32 * scale).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        );
    }
    Ok(ComposerImage {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.to_owned(),
        mime_type: mime_type.to_owned(),
        bytes: Arc::new(bytes),
        preview: Arc::new(preview),
    })
}

/// The clipboard's image as (mime type, bytes): `wl-paste` on Wayland,
/// `xclip` on X11. None when it holds no image, or text as well.
fn clipboard_image() -> Option<Result<(String, Vec<u8>), String>> {
    let run = |program: &str, args: &[&str]| {
        std::process::Command::new(program)
            .args(args)
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| output.stdout)
    };
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let types = if wayland {
        run("wl-paste", &["--list-types"])
    } else {
        run("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"])
    }?;
    let types = String::from_utf8_lossy(&types).to_string();
    let types: Vec<&str> = types.lines().map(str::trim).collect();
    // egui already pasted the clipboard's text (upstream lets an image win).
    if types
        .iter()
        .any(|t| t.starts_with("text/plain") || *t == "UTF8_STRING")
    {
        return None;
    }
    let Some(mime) = SUPPORTED_IMAGE_TYPES
        .iter()
        .find(|mime| types.contains(mime))
        .copied()
    else {
        return types.iter().any(|t| t.starts_with("image/")).then(|| {
            Err(
                "'image' is not a supported image type. Attach GIF, JPEG, PNG, or WebP images."
                    .to_owned(),
            )
        });
    };
    let bytes = if wayland {
        run("wl-paste", &["--no-newline", "--type", mime])
    } else {
        run("xclip", &["-selection", "clipboard", "-t", mime, "-o"])
    }?;
    Some(Ok((mime.to_owned(), bytes)))
}

/// Reads the clipboard's image on a background thread (a paste the text
/// clipboard could not serve).
pub(crate) fn paste_clipboard_image(incoming: &Incoming, ctx: &egui::Context) {
    let incoming = Arc::downgrade(incoming);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let Some(read) = clipboard_image() else {
            return;
        };
        // Nobody waits for it where the thread was deleted meanwhile.
        let Some(incoming) = incoming.upgrade() else {
            return;
        };
        // Clipboard images are named like the browser names them.
        let image = read.and_then(|(mime, bytes)| {
            let extension = mime.trim_start_matches("image/").replace("jpeg", "jpg");
            let (name, mime, bytes) = sized_image(&format!("image.{extension}"), &mime, bytes);
            composer_image(&name, &mime, bytes).map(Attached::Image)
        });
        if let Ok(mut incoming) = incoming.lock() {
            incoming.push(image);
        }
        ctx.request_repaint();
    });
}

/// Dropped files, for the composer.
pub(crate) fn add_dropped_files(
    incoming: &Incoming,
    ctx: &egui::Context,
    files: Vec<egui::DroppedFileHandle>,
) {
    let paths = files.iter().map(|f| f.path().to_path_buf()).collect();
    incoming::add_files(incoming, ctx, paths);
}

/// The attach button (`<input type="file" multiple>`): the portal's file
/// chooser, off the UI thread, then the chosen files like dropped ones.
pub(crate) fn pick_files(incoming: &Incoming, ctx: &egui::Context) {
    let incoming = Arc::downgrade(incoming);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let picked = rfd::FileDialog::new().pick_files();
        let Some(incoming) = incoming.upgrade() else {
            return;
        };
        match picked {
            Some(paths) => incoming::add_files(&incoming, &ctx, paths),
            // A cancel is `Some([])`; None means no chooser could open
            // (rfd loads libdbus at runtime to reach the portal).
            None => {
                if let Ok(mut incoming) = incoming.lock() {
                    incoming.push(Err(
                        "The file chooser could not open: no desktop portal (libdbus) was found."
                            .into(),
                    ));
                }
                ctx.request_repaint();
            }
        }
    });
}

/// Reads the file at `path`: a supported image shows inline, made smaller where
/// it is large, and anything else goes as a file, an image that stays over the
/// cap or that cannot be drawn here too.
fn read_attachment(name: &str, path: &std::path::Path) -> Result<Attached, String> {
    if path.is_dir() {
        // Without the slash that some file managers end it with.
        let path: std::path::PathBuf = path.components().collect();
        let path = path.to_str().ok_or_else(|| {
            format!("Couldn't get the path of \"{name}\". Type the folder path with @ instead.")
        })?;
        return Ok(Attached::Folder(path.to_owned()));
    }
    if let Some(mime) = mime_for_name(name) {
        let bytes = read_whole(path);
        let bytes = bytes.map_err(|_| format!("'{name}' could not be read as an image."))?;
        if let Some(bytes) = bytes {
            let (name, mime, bytes) = sized_image(name, mime, bytes);
            if let Ok(image) = composer_image(&name, &mime, bytes) {
                return Ok(Attached::Image(image));
            }
        }
    }
    composer_file(name, path).map(Attached::File)
}

/// The bytes of a file, none where it is over the cap: whatever size it says it has, it is not read
/// further.
fn read_whole(path: &std::path::Path) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let mut file = std::fs::File::open(path)?.take(MAX_FILE_BYTES + 1);
    file.read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= MAX_FILE_BYTES).then_some(bytes))
}

/// `insertComposerTextAtEnd` of `serializeComposerFileLink`: a link to the folder `path` after the
/// words of a prompt.
pub(crate) fn add_folder_link(prompt: &mut String, path: &str) {
    separate(prompt);
    prompt.push_str(&crate::ui::command_menu::file_link(path));
    prompt.push(' ');
}

/// Parts what `prompt` ends with from what is about to follow it (`ensureLeadingBoundary`).
pub(crate) fn separate(prompt: &mut String) {
    if !prompt.is_empty() && !prompt.ends_with(char::is_whitespace) {
        prompt.push(' ');
    }
}

/// `pastedTextDisposition`'s size: a paste this large goes as a file.
pub(crate) const PASTED_TEXT_FILE_BYTES: usize = 32 * 1024;
/// The first one's name.
pub(crate) const PASTED_NAME: &str = "pasted-text.txt";
pub(crate) const PASTE_TOO_LARGE: &str = "Pasted text is too large to attach";

impl App {
    /// A large paste as a text file attachment (`pasted-text.txt`, then
    /// `-2`…) read `into` what is being written, kept in memory while it is
    /// attached.
    fn attach_pasted_text(&self, text: String, into: &Incoming) -> Result<String, String> {
        let taken = |name: &str| {
            self.composer_files
                .iter()
                .any(|f| f.name.eq_ignore_ascii_case(name))
        };
        let name = (1..)
            .map(|n| {
                if n == 1 {
                    PASTED_NAME.to_owned()
                } else {
                    format!("pasted-text-{n}.txt")
                }
            })
            .find(|name| !taken(name))
            .unwrap_or_default();
        let bytes: Arc<[u8]> = Arc::from(text.into_bytes());
        let mut file = attachable_file(&name, bytes.len() as u64, FileSource::Pasted(bytes))?;
        file.mime_type = "text/plain;charset=utf-8".into();
        if let Ok(mut incoming) = into.lock() {
            incoming.push(Ok(Attached::File(file)));
        }
        Ok(name)
    }

    /// `attach_pasted_text`, and says so.
    pub(crate) fn attach_large_paste(&mut self, text: String, into: &Incoming) {
        use crate::ui::toasts::{Kind, Toast};
        let size = format_size(text.len() as u64);
        self.toasts.add(match self.attach_pasted_text(text, into) {
            Ok(name) => Toast::new(Kind::Info, format!("Large paste attached as {name}"))
                .description(format!(
                    "{size} · Use Ctrl+Shift+V to keep a large paste inline."
                )),
            Err(error) => Toast::new(Kind::Error, PASTE_TOO_LARGE).description(error),
        });
    }
}

/// The composer images as `UploadChatImageAttachment`s (inline data URLs).
pub(crate) fn upload_payload(images: &[ComposerImage]) -> Vec<Value> {
    use base64::Engine;
    images
        .iter()
        .map(|image| {
            let data = base64::engine::general_purpose::STANDARD.encode(image.bytes.as_slice());
            json!({
                "type": "image",
                "name": image.name,
                "mimeType": image.mime_type,
                "sizeBytes": image.bytes.len(),
                "dataUrl": format!("data:{};base64,{data}", image.mime_type),
            })
        })
        .collect()
}

impl App {
    /// Moves read attachments into the prompt, starting file uploads and
    /// reporting refusals.
    pub(crate) fn take_incoming_images(&mut self) {
        self.take_searched_pastes();
        let mut joined = false;
        for attached in read_so_far(&self.incoming_images) {
            let held = match self.prompt_aside() {
                Some(prompt) => prompt.attached(),
                None => self.composer_images.len() + self.composer_files.len(),
            };
            let Some(attached) = self.accept(attached, held) else {
                continue;
            };
            joined = true;
            if let Some(prompt) = self.prompt_aside() {
                prompt.attach(attached);
                self.attachment_changed();
                continue;
            }
            match attached {
                Attached::Image(image) => self.composer_images.push(image),
                Attached::File(file) => self.composer_files.push(file),
                Attached::Folder(path) => self.link_folder(&path),
            }
        }
        if joined {
            self.say_the_prompt_has_it();
        }
        self.take_incoming_elsewhere();
        self.take_answer_files();
    }

    /// A link to the folder `path` at the end of the words on screen.
    fn link_folder(&mut self, path: &str) {
        if self.page == Some(crate::app::Page::Design) {
            add_folder_link(&mut self.design_home.brief, path);
            return;
        }
        add_folder_link(&mut self.composer, path);
        self.attachment_changed();
        if let Some(ctx) = self.egui_ctx.clone() {
            self.place_composer_caret_at_end(&ctx);
        }
    }

    /// Records the uploads that ended, whatever is on screen: not all files are a composer's.
    pub(crate) fn take_finished_uploads(&mut self) {
        let finished: Vec<_> = match self.file_uploads.lock() {
            Ok(mut uploads) => uploads.drain(..).collect(),
            Err(_) => return,
        };
        for (id, attachment, result) in finished {
            // The server may have it all, and its answer be lost.
            if result.is_err() {
                self.delete_upload(&attachment);
            }
            self.finish_upload(&id, result.map(|()| attachment));
        }
    }

    /// What was read for a composer that already holds `held` attachments:
    /// starts a file's upload, or says why it is refused. A folder's path is
    /// one of this machine.
    pub(crate) fn accept(
        &mut self,
        attached: Result<Attached, String>,
        held: usize,
    ) -> Option<Attached> {
        let refusal = match attached {
            Ok(Attached::Folder(_)) if !self.server_is_local() => {
                "Folders can only be referenced on a server running on this computer".to_owned()
            }
            Ok(Attached::Folder(path)) => return Some(Attached::Folder(path)),
            Ok(_) if held >= MAX_ATTACHMENTS => too_many(),
            Ok(attached) => {
                if let Attached::File(file) = &attached {
                    let (key, method, payload) = file.next_request();
                    self.send_request(key, method, payload);
                }
                return Some(attached);
            }
            Err(error) => error,
        };
        self.notify(crate::ui::toasts::Kind::Error, refusal);
        None
    }

    /// The upload of the file `id` ended, whichever composer or answer holds it, or the message
    /// that leaves with it.
    fn finish_upload(&mut self, id: &str, result: Result<String, String>) {
        if self.leaving_file_uploaded(id, &result) {
            return;
        }
        match self.uploading_file(id) {
            Some(file) => {
                file.upload = Some(result);
                self.attachment_changed();
                self.say_if_not_copied(id);
            }
            // Removed while it uploaded.
            None => {
                if let Ok(attachment) = result {
                    self.delete_upload(&attachment);
                }
            }
        }
    }

    /// A sent file that does not come back is said: nobody has just attached it, who would look.
    fn say_if_not_copied(&mut self, id: &str) {
        let Some(file) = self.attached_file(id) else {
            return;
        };
        let (Some(Err(error)), Some(_)) = (&file.upload, file.source.copied()) else {
            return;
        };
        let refusal = format!("'{}' could not be copied: {error}", file.name);
        let composer = self.composer_of_file(id);
        self.on_behalf_of(composer, |app| app.refused(refusal, false));
    }

    /// The connection dropped before the upload of the file `id` had an
    /// address.
    pub(crate) fn upload_lost(&mut self, id: &str) {
        self.finish_upload(id, Err("The connection dropped.".into()));
    }

    /// An upload URL arrived: send the file's bytes to it off the UI thread.
    pub(crate) fn file_upload_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if let Some(attachment) = key.strip_prefix(FILE_DELETE) {
            if result.is_ok() {
                self.unwanted_uploads.remove(attachment);
            }
            return true;
        }
        if let Some(id) = key.strip_prefix(SENT_FILE) {
            self.sent_file_found(id, result);
            return true;
        }
        if self.answer_images_result(key, result) {
            return true;
        }
        let Some(id) = key.strip_prefix(FILE_UPLOAD) else {
            return false;
        };
        let target = result.as_ref().map_err(Clone::clone).and_then(|value| {
            let attachment = value["attachmentId"]
                .as_str()
                .ok_or("No upload was created.")?;
            let url = self.signed_url(value).ok_or("The upload URL is invalid.")?;
            Ok((attachment.to_owned(), url))
        });
        let (attachment, url) = match target {
            Ok(target) => target,
            Err(error) => {
                self.finish_upload(id, Err(error));
                return true;
            }
        };
        let Some(file) = self.uploading_file(id) else {
            // Removed meanwhile.
            self.delete_upload(&attachment);
            return true;
        };
        let (id, source, mime) = (file.id.clone(), file.source.clone(), file.mime_type.clone());
        let size = file.size;
        // Each thread that uploads holds the list.
        if Arc::strong_count(&self.file_uploads) > MAX_UPLOADS {
            self.delete_upload(&attachment);
            self.finish_upload(&id, Err("Too many other uploads have not ended.".into()));
            return true;
        }
        let uploads = self.file_uploads.clone();
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let sent = match source {
                FileSource::Disk(path) => read_whole(&path)
                    .ok()
                    .flatten()
                    .ok_or_else(|| "The file could not be read.".to_owned())
                    .and_then(|bytes| crate::http::post(&url, &mime, &bytes)),
                FileSource::Pasted(bytes) => crate::http::post(&url, &mime, &bytes),
                FileSource::Sent { url: from, .. } => {
                    read_sent(from, size).and_then(|bytes| crate::http::post(&url, &mime, &bytes))
                }
            };
            if let Ok(mut uploads) = uploads.lock() {
                uploads.push((id, attachment, sent));
            }
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
        true
    }

    /// Where to read the sent file `id`, or why the server does not say: it can go up again.
    fn sent_file_found(&mut self, id: &str, result: &Result<Value, String>) {
        let found = result.as_ref().map_err(Clone::clone);
        let found = found.and_then(|signed| self.signed_url(signed).ok_or(NO_ADDRESS.into()));
        let found = match found {
            Ok(found) => found,
            Err(error) => return self.finish_upload(id, Err(error)),
        };
        // It may have been removed meanwhile.
        let Some(file) = self.uploading_file(id) else {
            return;
        };
        if let FileSource::Sent { url, .. } = &mut file.source {
            *url = Some(found);
        }
        let (key, method, payload) = file.next_request();
        self.send_request(key, method, payload);
    }

    /// Uploads the attached file `id` again.
    pub(crate) fn retry_upload(&mut self, id: &str) {
        let Some(file) = self.attached_file(id) else {
            return;
        };
        file.upload = None;
        // The address that the server signed may have expired since.
        if let FileSource::Sent { url, .. } = &mut file.source {
            *url = None;
        }
        let (key, method, payload) = file.next_request();
        self.send_request(key, method, payload);
        self.attachment_changed();
    }

    /// Takes the file at `index` out of the composer, and the chips that named it.
    pub(crate) fn remove_file(&mut self, index: usize) {
        let file = self.composer_files.remove(index);
        let upload = file.upload.and_then(Result::ok);
        if let Some(attachment) = &upload {
            self.delete_upload(attachment);
        }
        let Some(sent) = file.source.copied() else {
            return;
        };
        let its_own = |record: &Value| {
            let id = record["attachmentId"].as_str();
            id.is_some_and(|id| id == sent || upload.as_deref() == Some(id))
        };
        let gone = self.composer_contexts.extract_if(.., |r| its_own(r));
        let gone: HashSet<_> = gone
            .filter_map(|record| record["contextId"].as_str().map(str::to_owned))
            .collect();
        crate::ui::prompt_history::drop_references(&mut self.composer, |id| gone.contains(id));
    }

    /// Before a message leaves: its contexts name the copies of the files that they are about.
    pub(crate) fn name_copies(&mut self) {
        let copies = self.composer_files.iter().filter_map(|file| {
            let copy = file.upload.as_ref()?.as_ref().ok()?;
            Some((file.source.copied()?.to_owned(), copy.clone(), file.kind()))
        });
        let copies: Vec<_> = copies.collect();
        if copies.is_empty() {
            return;
        }
        let records = std::mem::take(&mut self.composer_contexts);
        let mut message = json!({"context": {"records": records}});
        for (sent, copy, kind) in copies {
            rename_attachment(&mut message, &sent, &copy, kind);
        }
        if let Value::Array(records) = message["context"]["records"].take() {
            self.composer_contexts = records;
        }
    }

    /// Drops a pending upload the message will not send. What the connection takes with it is
    /// asked again once the server is back.
    pub(crate) fn delete_upload(&mut self, attachment: &str) {
        self.unwanted_uploads.insert(attachment.to_owned());
        self.send_request(
            format!("{FILE_DELETE}{attachment}"),
            "attachments.delete",
            json!({"attachmentId": attachment}),
        );
    }

    /// The server is back: the uploads that it was to delete, it may have still.
    pub(crate) fn delete_unwanted_uploads(&mut self) {
        for attachment in self.unwanted_uploads.clone() {
            self.delete_upload(&attachment);
        }
    }

    /// The composer's files as `file` attachments, or why the message has
    /// to wait.
    pub(crate) fn file_attachments(&self) -> Result<Vec<Value>, String> {
        if incoming::reading(&self.incoming_images) {
            return Err("Wait for the attachments to be read.".to_owned());
        }
        file_attachments(&self.composer_files)
    }
}

/// `files` as `file` attachments, or why what they go with has to wait.
pub(crate) fn file_attachments(files: &[ComposerFile]) -> Result<Vec<Value>, String> {
    files
        .iter()
        .map(|file| match &file.upload {
            None => Err("Wait for the files to finish uploading.".to_owned()),
            Some(Err(error)) => Err(format!(
                "'{}' could not be uploaded: {error} Try again, or remove it.",
                file.name
            )),
            Some(Ok(id)) => Ok(json!({"type": file.kind(), "id": id, "name": file.name,
                "mimeType": file.mime_type, "sizeBytes": file.size})),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// However many a discussion holds, a forge is asked for a few at once.
    #[test]
    fn few_images_are_asked_of_a_forge_at_once() {
        let turns: Vec<Turn> = (0..100).filter_map(|_| Turn::take()).collect();
        assert!(turns.len() <= 8, "{}", turns.len());
        drop(turns);
        // Each is another's as it ends; tests beside this one take some too.
        let next = (0..500).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            Turn::take()
        });
        assert!(next.is_some());
    }

    /// The lightbox asks for an image's full size once zoomed in: 10,000 pixels a side passes
    /// the 8,192 that wgpu's default limits allow.
    #[test]
    fn textures_stay_within_the_gpus_limit() {
        assert_eq!(within_texture_limit(10_000, 6_000, 8_192), (8_192, 4_915));
        assert_eq!(within_texture_limit(3_000, 20_000, 8_192), (1_228, 8_192));
        assert_eq!(within_texture_limit(8_192, 100, 8_192), (8_192, 100));
        assert_eq!(within_texture_limit(1, 100_000, 8_192), (1, 8_192));
    }

    /// A large paste attached to a message leaves no file behind, readable by other users of
    /// the machine: it waits in memory for its upload.
    #[test]
    fn a_pasted_text_leaves_no_file() {
        let mut harness = crate::app::offline_harness();
        let app = harness.state_mut();
        let text = "pasted".repeat(10_000);
        let into = app.incoming_images.clone();
        let name = app.attach_pasted_text(text.clone(), &into);
        assert_eq!(name.as_deref(), Ok("pasted-text.txt"));
        let Some(Ok(Attached::File(file))) = read_so_far(&into).pop() else {
            panic!("the paste was not attached as a file");
        };
        let FileSource::Pasted(bytes) = &file.source else {
            panic!("the paste was written to the disk");
        };
        assert_eq!(&bytes[..], text.as_bytes());
        assert_eq!(file.size, text.len() as u64);
    }

    /// An SVG's size is only declared: 70 bytes may ask for 100,000 pixels a side (40 GB), from
    /// an answer's image or a `data:` URL. It is refused, as a PNG that large is.
    #[test]
    fn an_svg_declaring_a_huge_size_is_refused() {
        let svg = |side: u32| {
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}"/>"#)
        };
        assert!(decode(svg(100_000).as_bytes()).is_none());
        assert!(decode(svg(16_385).as_bytes()).is_none());
        let small = decode(svg(64).as_bytes()).expect("a small SVG is drawn");
        assert_eq!(small.dimensions(), (64, 64));
    }

    /// A stranger's SVG that names a file of this machine does not have it drawn.
    #[test]
    fn an_svg_reads_no_file() {
        use base64::Engine;
        let red = r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/></svg>"#;
        let file = std::env::temp_dir().join(format!("pluto-svg-{}.svg", std::process::id()));
        std::fs::write(&file, red).unwrap();
        let drawn = |href: &str| {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><image href="{href}" width="4" height="4"/></svg>"#
            );
            decode(svg.as_bytes())
                .expect("the SVG is drawn")
                .get_pixel(2, 2)
                .0
        };
        let read = drawn(&file.display().to_string());
        std::fs::remove_file(&file).unwrap();
        assert_eq!(read, [0; 4]);
        // One it carries in itself shows.
        let inside = base64::engine::general_purpose::STANDARD.encode(red);
        let inside = drawn(&format!("data:image/svg+xml;base64,{inside}"));
        assert_eq!(inside, [255, 0, 0, 255]);
    }

    #[test]
    fn uploads_are_data_urls() {
        let image = ComposerImage {
            id: "a".into(),
            name: "image.png".into(),
            mime_type: "image/png".into(),
            bytes: Arc::new(vec![1, 2, 3]),
            preview: Arc::new(image::RgbaImage::new(1, 1)),
        };
        let payload = upload_payload(&[image]);
        assert_eq!(payload[0]["dataUrl"], "data:image/png;base64,AQID");
        assert_eq!(payload[0]["sizeBytes"], 3);
        assert_eq!(mime_for_name("Shot.JPG"), Some("image/jpeg"));
        assert_eq!(mime_for_name("photo.heic"), None);
    }

    #[test]
    fn files_carry_their_type_and_size() {
        assert_eq!(file_mime("Rapport.PDF"), "application/pdf");
        assert_eq!(file_mime("notes"), "application/octet-stream");
        assert_eq!(file_kind("Rapport.pdf"), "PDF");
        assert_eq!(file_kind("backup.snapshot"), "File");
        assert_eq!(file_kind("README"), "File");
        assert_eq!(format_size(12), "12 B");
        assert_eq!(format_size(340_000), "340 KB");
        assert_eq!(format_size(1_250_000), "1.2 MB");
        let (per_row, size) = file_grid(3, 460.0);
        assert_eq!(per_row, 2);
        assert_eq!(size, Vec2::new(448.0, 112.0));
    }

    #[test]
    fn grids_follow_upstream() {
        let (height, cell) = grid_size(1, 500.0);
        assert_eq!(cell, Vec2::new(101.0, 75.75));
        assert_eq!(height, 75.75);
        let (height, _) = grid_size(3, 500.0);
        assert_eq!(height, 75.75 * 2.0 + 8.0);
    }

    #[test]
    fn cover_crops_the_long_side() {
        let source = image::RgbaImage::from_pixel(400, 100, image::Rgba([1, 2, 3, 255]));
        let out = cover(&source, 40, 30);
        assert_eq!((out.width(), out.height()), (40, 30));
    }
}
