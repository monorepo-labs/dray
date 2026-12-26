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
use crate::{Size, header_size};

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

/// Decodes `bytes` whole, or as large as a texture goes where they are longer.
pub(crate) fn decode(decoder: &ImageCache, bytes: Arc<[u8]>) -> Option<Image> {
    let size = upright(&bytes);
    let image = if size.is_some_and(|size| size.w.max(size.h) > MAX_SIDE) {
        let side = MAX_SIDE as f32;
        decoder.load_resized_with_limits(bytes, [side, side], 1.0, SurfaceFit::Fit, limits())
    } else if size.is_some() {
        decoder.load_with_limits(bytes, limits())
    } else {
        // A drawing.
        decoder.load(bytes)
    };
    image.wait().is_ok().then_some(image)
}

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
    let head = &bytes[..bytes.len().min(64)];
    head.starts_with(b"GIF8") || (head.starts_with(b"RIFF") && head.windows(4).any(|w| w == b"ANIM"))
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
