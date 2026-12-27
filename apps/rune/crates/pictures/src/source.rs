//! Where a picture's bytes come from, and reading them off the UI thread.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use dray_core::events::ImageRef;
use rune::{Image, ImageCache, ImageLimits, SurfaceFit};
use ui_base::store::place::qualify;
use ui_base::{Shown, Value, turns};
use ui_wire::Wire;

use crate::cache::fingerprint;
use crate::clip::is_far;
use crate::media_path::basename;
use crate::rested::{SMALL, boxes};
use crate::size::Seen;
use crate::{Room, Size, header_size};

/// One picture a message shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// What it is remembered by: its path, as qualified for its server.
    pub key: String,
    /// The `data:` or web address of one with no path.
    pub(crate) url: Option<Arc<str>>,
    pub name: String,
    /// What the markdown says it shows.
    pub(crate) alt: Option<Arc<str>>,
}

impl Picture {
    /// The picture file at `path`, qualified for its server.
    pub fn file(path: impl Into<String>) -> Picture {
        let key = path.into();
        let name = basename(&key).to_string();
        Picture {
            key,
            url: None,
            name,
            alt: None,
        }
    }

    /// This picture as `server` spells its path, qualified for the server.
    pub fn on(mut self, server: &str) -> Picture {
        if self.url.is_none() {
            self.key = qualify(&self.key, server);
        }
        self
    }

    /// This picture, read out as `alt`: the words its markdown gave it.
    pub fn alt(mut self, alt: &str) -> Picture {
        self.alt = (!alt.is_empty()).then(|| alt.into());
        self
    }

    /// On someone else's server, rather than a file or in the message itself.
    pub(crate) fn is_web(&self) -> bool {
        self.url.as_ref().is_some_and(|url| !url.starts_with("data:"))
    }

    /// What its button is called.
    pub(crate) fn label(&self) -> String {
        self.alt.as_deref().unwrap_or(&self.name).into()
    }

    /// The picture at a `data:` or web address.
    pub fn url(url: &str) -> Picture {
        let key = match url.starts_with("data:") {
            true => format!("data:{:x}", fingerprint(url.as_bytes())),
            false => url.to_string(),
        };
        Picture {
            key,
            url: Some(url.into()),
            name: "image".into(),
            alt: None,
        }
    }

    /// The copy Dray archived where there is one, else the address it came with.
    /// `None` for a picture with neither.
    pub fn of(image: &ImageRef) -> Option<Picture> {
        match (&image.path, &image.url) {
            (Some(path), _) if !path.is_empty() => Some(Picture::file(path)),
            (_, Some(url)) if !url.is_empty() => Some(Picture::url(url)),
            _ => None,
        }
    }
}

/// One thing a message or a stretch of work shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Media {
    Picture(Picture),
    /// A recording's or a video's path, qualified for its server.
    Video(String),
}

impl Media {
    /// What a stretch of work made. `None` for a picture with nowhere to read it.
    pub fn of(made: &turns::media::Media) -> Option<Media> {
        match made {
            turns::media::Media::Image(image) => Picture::of(image).map(Media::Picture),
            turns::media::Media::Video(path) => Some(Media::Video(path.clone())),
        }
    }

    /// This as `server` spells its path, qualified for the server.
    pub fn on(self, server: &str) -> Media {
        match self {
            Media::Picture(p) => Media::Picture(p.on(server)),
            Media::Video(path) => Media::Video(qualify(&path, server)),
        }
    }

    /// It as the viewer and the player take it.
    pub fn shown(&self) -> Shown {
        let src = match self {
            Media::Picture(Picture { url: Some(url), .. }) => url,
            other => other.path(),
        };
        Shown {
            src: src.to_string(),
            name: self.name().to_string(),
            video: self.picture().is_none(),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Media::Picture(p) => &p.name,
            Media::Video(path) => basename(path),
        }
    }

    /// What tells it from every other: its path, or its picture's key.
    pub(crate) fn path(&self) -> &str {
        match self {
            Media::Picture(p) => &p.key,
            Media::Video(path) => path,
        }
    }

    pub fn picture(&self) -> Option<&Picture> {
        match self {
            Media::Picture(p) => Some(p),
            Media::Video(_) => None,
        }
    }
}

/// Back from what [`Media::shown`] makes of it.
impl From<&Shown> for Media {
    fn from(Shown { src, name, video }: &Shown) -> Media {
        if *video {
            return Media::Video(src.clone());
        }
        let picture = if is_path(src) {
            Picture::file(src)
        } else {
            Picture::url(src)
        };
        Media::Picture(Picture {
            name: name.clone(),
            ..picture
        })
    }
}

/// One for every read: the app's HTTP client keeps its connections on it.
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        let one = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build();
        one.expect("could not start the pictures' runtime")
    })
}

/// The folders a picture is read from directly: what the server's `/file`
/// serves. Everything else goes through `read_file`, which has rules of its own.
fn own_folders() -> &'static [PathBuf] {
    static FOLDERS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    FOLDERS.get_or_init(|| {
        if cfg!(test) {
            return vec![concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures").into()];
        }
        let Ok(home) = runtime().block_on(dray_core::store::get_home_app_dir()) else {
            return Vec::new();
        };
        let folders = ["attachments", "browser/recordings", "browser/shots"];
        folders.iter().map(|f| home.join(f)).collect()
    })
}

/// `path` where it is a file of Dray's own, links followed first.
pub(crate) fn own_file(path: &str) -> Option<PathBuf> {
    within(path, own_folders())
}

fn within(path: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    let real = Path::new(path).canonicalize().ok()?;
    let inside = |folder: &PathBuf| folder.canonicalize().is_ok_and(|f| real.starts_with(f));
    folders.iter().any(inside).then_some(real)
}

/// The bytes of one of Dray's own files, this machine's or, over its server's
/// `/file`, another's, waited for while `wanted`. `None` where it is not one.
pub(crate) fn read_own(
    wire: &Wire,
    path: &str,
    wanted: impl Fn() -> bool + Send + Sync + 'static,
) -> Option<Arc<[u8]>> {
    if is_far(path) {
        return wire.file_now(path, None, wanted).ok().map(|file| file.body);
    }
    std::fs::read(own_file(path)?).ok().map(Into::into)
}

/// Enough of a file for most headers to say its size in. A JPEG's can sit past
/// its metadata, so a miss reads the whole of it.
const HEAD: usize = 64 * 1024;

/// The size `bytes` are drawn at, turned as their metadata says.
fn upright(bytes: &[u8]) -> Option<Size> {
    let info = rune::probe_raster(bytes, limits()).ok()?;
    info.upright_size.and_then(|[w, h]| Size::new(w, h))
}

/// The size in the header of one of Dray's own files, as it is drawn upright.
/// `None` where it is not one, so a refusal; `Some(None)` where it says none.
pub(crate) fn own_size(wire: &Wire, path: &str) -> Option<Option<Size>> {
    if is_far(path) {
        // One picture is asked at a time, so a server that never answers is
        // let go. That says nothing of whether the picture is Dray's own.
        let until = Instant::now() + PATIENCE;
        let wanted = move || Instant::now() < until;
        return match read_own(wire, path, wanted) {
            Some(bytes) => Some(upright(&bytes).or_else(|| header_size(&bytes))),
            None if wanted() => None,
            None => Some(None),
        };
    }
    let mut file = std::fs::File::open(own_file(path)?).ok()?;
    let mut bytes = Vec::new();
    file.by_ref().take(HEAD as u64).read_to_end(&mut bytes).ok()?;
    if let Some(size) = upright(&bytes) {
        return Some(Some(size));
    }
    file.read_to_end(&mut bytes).ok()?;
    Some(upright(&bytes).or_else(|| header_size(&bytes)))
}

/// How long someone else's server, which may never answer, is waited on.
pub(crate) const PATIENCE: Duration = Duration::from_secs(30);

/// More than any picture comes to. A message can name any address, and what is
/// at it is held whole.
const LARGEST: usize = 64 * 1024 * 1024;

/// The bytes at a `data:` or web address, given up after `patience` or once
/// `stop` says nobody wants them.
pub(crate) fn read_url(url: &str, patience: Duration, stop: impl Fn() -> bool) -> Option<Vec<u8>> {
    if url.starts_with("data:") {
        return data_url_bytes(url);
    }
    dray_core::install_tls();
    runtime().block_on(async {
        let read = async {
            let ask = dray_core::http().get(url).timeout(patience).send();
            let mut answer = ask.await.ok()?.error_for_status().ok()?;
            let mut bytes = Vec::new();
            while let Some(chunk) = answer.chunk().await.ok()? {
                if bytes.len() + chunk.len() > LARGEST {
                    return None;
                }
                bytes.extend_from_slice(&chunk);
            }
            Some(bytes)
        };
        let stopped = async {
            while !stop() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::select! {
            bytes = read => bytes,
            () = stopped => None,
        }
    })
}

/// Rune takes no texture longer than this a side.
const MAX_SIDE: u32 = 8192;

/// How a picture is decoded: within Rune's own limits on what it makes, with
/// room for a long page's screenshot to be made it from. Its pixels go once the
/// graphics card has them, and are decoded again should that lose them. An
/// animation keeps its own.
pub(crate) fn limits() -> ImageLimits {
    let pixels = u64::from(MAX_SIDE) * u64::from(MAX_SIDE) * 2;
    ImageLimits::new()
        .with_max_source_side(MAX_SIDE * 8)
        .with_max_source_pixels(pixels)
        .with_max_source_alloc(pixels * 4)
        .with_gpu_only(true)
}

/// A picture's pixels, as many as its rooms need.
pub(crate) struct Decoded {
    pub image: Image,
    /// Its own size, whatever that of `image`.
    pub size: Option<Size>,
    /// How large `image` is beside that. `None` where it comes in no other size.
    pub scale: Option<f32>,
    /// Whether smaller copies of it come along.
    pub mips: bool,
    /// What it was decoded from, which Rune keeps as well.
    pub bytes: Arc<[u8]>,
    /// What stands in while the graphics card has none of `image`. `None` for what
    /// needs none: an animation, a drawing, one with `mips`, whose smallest stay
    /// there, and one as small as [`KEPT`].
    pub small: Option<rune::Pixels>,
}

/// Decodes `bytes` for `rooms`, and no larger than a texture goes. An animation
/// and a drawing have one size alone.
///
/// One size is all it comes in for one room: with smaller ones beside it, a pane
/// dragged narrower would ask for the next, which draws nothing till it is
/// decoded again. For rooms far apart it has them, and keeps its pixels.
pub(crate) fn decode(decoder: &ImageCache, bytes: Arc<[u8]>, rooms: &[Room], seen: Seen) -> Option<Decoded> {
    let large = |size: &Size| size.w.max(size.h) > MAX_SIDE;
    let size = upright(&bytes).filter(|size| large(size) || !moves(&bytes));
    let needed = size.map(|size| (size, needed(rooms, size, seen)));
    // How large that is drawn is not known, so it keeps all it may need.
    let mips = rooms.contains(&Room::Whole) || needed.is_some_and(|(_, need)| need.varied);
    let limits = match mips {
        true => limits().with_gpu_only(false),
        false => limits().with_mips(false),
    };
    let image = match needed {
        Some((size, Need { scale, .. })) if scale < 1.0 || large(&size) => {
            let Size { w, h } = size.scaled(scale);
            let side = |n: u32| n.min(MAX_SIDE) as f32;
            decoder.load_resized_with_limits(bytes.clone(), [side(w), side(h)], 1.0, SurfaceFit::Fit, limits)
        }
        Some(_) => decoder.load_with_limits(bytes.clone(), limits),
        None => decoder.load(bytes.clone()),
    };
    // Before a wait for it, by the end of which its pixels may be gone.
    let small = needed.filter(|_| !mips).and_then(|_| shrunk(decoder, &image, &bytes));
    image.wait().ok()?;
    let whole = || {
        let [w, h] = image.intrinsic_size()?;
        Size::new(w.round() as u32, h.round() as u32)
    };
    Some(Decoded {
        size: size.or_else(whole),
        scale: needed.map(|(_, need)| need.scale),
        mips,
        bytes,
        image,
        small,
    })
}

/// The longest side of what Rune leaves on the graphics card, window hidden or not.
const KEPT: u32 = 64;

/// A copy of `image`, which is `bytes`, no larger than [`SMALL`]. Pixels of our own,
/// as Rune lets go of its images' together.
fn shrunk(decoder: &ImageCache, image: &Image, bytes: &Arc<[u8]>) -> Option<rune::Pixels> {
    let (w, h, rgba) = loop {
        if let Some(rgba) = image.pixels().to_rgba() {
            break rgba;
        }
        if image.is_ready() {
            // The graphics card has them already, and they went.
            let [w, h] = image.size().filter(|[w, h]| *w.max(h) > KEPT)?;
            let limits = limits().with_gpu_only(false);
            let side = [w.max(h).min(SMALL) as f32; 2];
            let again = decoder.load_resized_with_limits(bytes.clone(), side, 1.0, SurfaceFit::Fit, limits);
            again.wait().ok()?;
            let (w, h, rgba) = again.pixels().to_rgba()?;
            return Some(rune::Pixels::from_rgba(w, h, rgba));
        }
        std::thread::sleep(Duration::from_micros(300));
    };
    let long = w.max(h);
    if long <= KEPT {
        return None;
    }
    let side = |n: u32| (n * long.min(SMALL) / long).max(1);
    let (sw, sh) = (side(w), side(h));
    Some(rune::Pixels::from_rgba(sw, sh, averaged(rgba, (w, h), (sw, sh))))
}

/// All of the picture `bytes` hold at `size`, in pixels of our own.
pub(crate) fn copy(bytes: &[u8], [w, h]: [u32; 2]) -> Option<rune::Pixels> {
    let (w, h, rgba) = rune::image::raster_rgba_contain(bytes, w, h, limits().with_gpu_only(false)).ok()?;
    Some(rune::Pixels::from_rgba(w, h, rgba))
}

/// [`boxes`] for colours with an alpha. A clear pixel is black, which would darken
/// the edge it is averaged into, so each counts by its alpha.
fn averaged(mut rgba: Vec<u8>, from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    // A screenshot, mostly, and read while a flick waits for it.
    if rgba.as_chunks::<4>().0.iter().all(|[.., alpha]| *alpha == 255) {
        return boxes(&rgba, from.0 as usize * 4, 4, from, to);
    }
    let each = |rgba: &mut [u8], of: fn(u32, u32) -> u32| {
        for [colour @ .., alpha] in rgba.as_chunks_mut::<4>().0 {
            for value in colour {
                *value = of(u32::from(*value), u32::from(*alpha)).min(255) as u8;
            }
        }
    };
    each(&mut rgba, |value, alpha| (value * alpha + 127) / 255);
    let mut small = boxes(&rgba, from.0 as usize * 4, 4, from, to);
    each(&mut small, |value, alpha| (value * 255 + alpha / 2) / alpha.max(1));
    small
}

/// Has the graphics card take `image` in, and waits till it has: one put on screen
/// before that draws nothing. Given up on after a while, since a card may be gone.
pub(crate) fn upload(image: &Image) {
    let until = Instant::now() + Duration::from_millis(300);
    image.warm();
    while !image.is_resident() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What a picture has to be for every place it is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Need {
    /// How large beside its own size.
    pub scale: f32,
    /// Whether one of them is so much smaller than another that it would be
    /// jagged drawn from the same pixels.
    pub varied: bool,
}

/// What a picture of `size` has to be for every one of `rooms`.
pub(crate) fn needed(rooms: &[Room], size: Size, seen: Seen) -> Need {
    let scales = || rooms.iter().map(|room| room.scale(size, seen));
    let scale = scales().reduce(f32::max).unwrap_or(1.0);
    Need {
        scale,
        varied: scales().any(|small| small * SPARE < scale),
    }
}

/// How much larger than it is drawn a picture may be.
pub(crate) const SPARE: f32 = 1.25;

pub(crate) fn data_url_bytes(url: &str) -> Option<Vec<u8>> {
    let (head, body) = url.strip_prefix("data:")?.split_once(',')?;
    match head.ends_with(";base64") {
        true => base64::engine::general_purpose::STANDARD.decode(body).ok(),
        false => Some(unescape(body)),
    }
}

/// Undoes a URL's `%41`.
fn unescape(body: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(body.len());
    let mut rest = body.as_bytes();
    while let [first, after @ ..] = rest {
        let code = after.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
        match code.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) if *first == b'%' => {
                bytes.push(byte);
                rest = &after[2..];
            }
            _ => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    bytes
}

/// Whether `bytes` are an animation, which a still would stop.
pub(crate) fn moves(bytes: &[u8]) -> bool {
    let webp = || bytes.starts_with(b"RIFF") && bytes.get(12..16) == Some(b"VP8X");
    let told = || bytes.get(20).is_some_and(|flags| flags & 0x02 != 0);
    bytes.starts_with(b"GIF8") || (webp() && told()) || png_moves(bytes)
}

/// Whether a PNG says, ahead of its pixels, that it has more than one frame.
fn png_moves(bytes: &[u8]) -> bool {
    let Some(mut rest) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    while let Some((head, after)) = rest.split_first_chunk::<8>() {
        let [a, b, c, d, kind @ ..] = *head;
        match &kind {
            b"acTL" => return true,
            b"IDAT" | b"IEND" => return false,
            _ => {}
        }
        // Its bytes, and a checksum.
        let long = u32::from_be_bytes([a, b, c, d]) as usize;
        let Some(next) = long.checked_add(4).and_then(|long| after.get(long..)) else {
            return false;
        };
        rest = next;
    }
    false
}

/// The size in a `data:` URL's header.
pub(crate) fn data_url_size(url: &str) -> Option<Size> {
    /// [`HEAD`] in whole groups of four.
    const START: usize = HEAD.div_ceil(3) * 4;
    let (head, body) = url.strip_prefix("data:")?.split_once(',')?;
    head.ends_with(";base64").then_some(())?;
    let size = |part: &str| header_size(&base64::engine::general_purpose::STANDARD.decode(part).ok()?);
    match body.get(..START) {
        Some(start) => size(start).or_else(|| size(body)),
        None => size(body),
    }
}

/// The `data:` URL in a `read_file` reply, where the file is a picture.
pub(crate) fn picture_reply(reply: &ui_base::Reply) -> Option<&str> {
    let body = reply.as_ref().ok()?;
    (body["kind"] == "image").then(|| body["dataUrl"].as_str()).flatten()
}

/// Whether `key`'s size is worth remembering across launches: a path, not an address.
pub(crate) fn is_path(key: &str) -> bool {
    !["data:", "http:", "https:"]
        .iter()
        .any(|scheme| key.starts_with(scheme))
}

/// [`Value`] rows of `sizes` for paths alone.
pub(crate) fn paths_only(sizes: Value) -> Value {
    let Value::Array(rows) = sizes else { return sizes };
    let keep = rows.into_iter().filter(|row| row[0].as_str().is_some_and(is_path));
    keep.collect()
}

#[cfg(test)]
#[path = "tests/source.rs"]
mod tests;
