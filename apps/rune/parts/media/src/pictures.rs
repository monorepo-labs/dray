//! A picture's bytes and pixels, small for a thumbnail and whole for the viewer.
//!
//! PARTS.md's "pictures" is to own loading for the whole app, its budget and
//! its remembered sizes. Until it is in, this is what the viewer needs of it.

use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rune::{Image, ImageCache, ImageLimits, probe_raster};
use ui_base::{App, json};

use crate::State;

/// The longest side a thumbnail is decoded to, in points. An 80px tile crops
/// a wide screenshot to its height, so it needs more than its own size.
const THUMB: f32 = 160.0;
/// How large a drawing with no size of its own is rasterized.
const WHOLE: f32 = 1024.0;
const SCALE: f32 = 2.0;
/// The longest side Rune draws, in pixels.
const LONGEST: f32 = 8192.0;
/// Small pictures kept, at under half a megabyte each.
const KEPT: usize = 200;
/// The largest file read off this machine's disk, in bytes.
const LARGEST: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cut {
    Thumb,
    Whole,
}

#[derive(Default)]
pub struct Pictures {
    cache: Option<ImageCache>,
    held: HashMap<(Cut, String), Held>,
    /// How many places each is drawn in. One on screen is never let go.
    shown: HashMap<String, usize>,
}

enum Held {
    Asking,
    Failed,
    /// With its own size, which one scaled down no longer tells.
    Image(Image, Option<[f32; 2]>),
}

/// What there is to draw.
pub enum Drawn<'a> {
    Pending,
    Failed,
    /// The picture and its own size, before any scaling.
    Ready(&'a Image, [f32; 2]),
}

impl Pictures {
    pub fn get(&self, cut: Cut, src: &str) -> Drawn<'_> {
        match self.held.get(&(cut, src.to_string())) {
            Some(Held::Image(i, _)) if i.error().is_some() => Drawn::Failed,
            Some(Held::Image(i, size)) if i.is_ready() => {
                Drawn::Ready(i, size.or(i.intrinsic_size()).unwrap_or([1.0; 2]))
            }
            Some(Held::Failed) => Drawn::Failed,
            _ => Drawn::Pending,
        }
    }

    /// Whether `src` was read and is no picture.
    pub fn broken(&self, src: &str) -> bool {
        [Cut::Thumb, Cut::Whole]
            .iter()
            .any(|cut| matches!(self.get(*cut, src), Drawn::Failed))
    }

    /// `src` is drawn somewhere, until [`Pictures::release`].
    pub fn hold(&mut self, src: &str) {
        *self.shown.entry(src.into()).or_default() += 1;
    }

    pub fn release(&mut self, src: &str) {
        if let Some(count) = self.shown.get_mut(src) {
            *count -= 1;
            if *count == 0 {
                self.shown.remove(src);
            }
        }
    }

    /// Makes room for another thumbnail.
    fn trim(&mut self) {
        let small = |cut: Cut| cut == Cut::Thumb;
        if self.held.keys().filter(|(cut, _)| small(*cut)).count() < KEPT {
            return;
        }
        let shown = &self.shown;
        self.held
            .retain(|(cut, src), h| !small(*cut) || shown.contains_key(src) || matches!(h, Held::Asking));
    }

    /// Lets go of every whole picture but these.
    pub fn keep_whole(&mut self, srcs: &[&str]) {
        self.held
            .retain(|(cut, src), _| *cut == Cut::Thumb || srcs.contains(&src.as_str()));
    }
}

/// Reads it, again if it is held: agents rewrite `/tmp/shot.png`. What is held
/// draws until then, and the same bytes come back as the same picture.
pub fn read(app: &mut App, cut: Cut, src: &str) {
    let pictures = &mut app.part_mut::<State>().pictures;
    let key = (cut, src.to_string());
    match pictures.held.get(&key) {
        Some(Held::Asking) => return,
        Some(Held::Image(..)) => {}
        _ => {
            if cut == Cut::Thumb {
                pictures.trim();
            }
            pictures.held.insert(key.clone(), Held::Asking);
        }
    }
    if let Some(url) = src.strip_prefix("data:") {
        return land(app, key, decode(url));
    }
    // Bytes of its own where the file is on this machine: `read_file` stops at
    // 5MB, which a Retina screenshot passes.
    let path = src.to_string();
    match app.handle() {
        Some(handle) => drop(std::thread::spawn(move || {
            let bytes = from_disk(&path);
            handle.update(move |app, _| landed_or_asked(app, key, bytes));
        })),
        None => landed_or_asked(app, key, from_disk(&path)),
    }
}

/// The file's bytes, where it is a plain one of a picture's size. A message can
/// name anything: `/dev/zero` never ends, and a pipe never answers.
fn from_disk(path: &str) -> Option<Vec<u8>> {
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(LARGEST + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= LARGEST).then_some(bytes)
}

/// [`read`], for one not held or asked for yet.
pub fn want(app: &mut App, cut: Cut, src: &str) {
    if !app.part_mut::<State>().pictures.held.contains_key(&(cut, src.into())) {
        read(app, cut, src);
    }
}

fn landed_or_asked(app: &mut App, key: (Cut, String), bytes: Option<Vec<u8>>) {
    if let Some(bytes) = bytes {
        let svg = key.1.to_ascii_lowercase().ends_with(".svg");
        let mime = if svg { "image/svg+xml" } else { "" };
        return land(app, key, Some((mime.into(), bytes)));
    }
    let args = json!({ "path": key.1 });
    app.call("read_file", args, move |app, reply, _| {
        let body = reply.unwrap_or_default();
        let url = body["dataUrl"].as_str().and_then(|u| u.strip_prefix("data:"));
        land(app, key, url.and_then(decode));
    });
}

fn land(app: &mut App, key: (Cut, String), bytes: Option<(String, Vec<u8>)>) {
    let waker = crate::waker(app);
    let still = app.handle().is_none();
    let pictures = &mut app.part_mut::<State>().pictures;
    // The viewer shut, or stepped past it, while it was read.
    if !pictures.held.contains_key(&key) {
        return;
    }
    let cache = pictures.cache.get_or_insert_with(|| ImageCache::new(waker));
    let held = match bytes {
        None => Held::Failed,
        Some((mime, bytes)) => {
            let bytes: Arc<[u8]> = bytes.into();
            let size = probe_raster(&bytes, limits()).ok();
            let size = size.map(|i| i.upright_size.unwrap_or(i.encoded_size).map(|px| px as f32));
            let image = match key.0 {
                Cut::Thumb if moves(&bytes) => cache.load(bytes),
                Cut::Thumb => cache.load_scaled_with_limits(bytes, THUMB, SCALE, limits()),
                Cut::Whole if size.is_some_and(huge) => cache.load_scaled_with_limits(bytes, LONGEST, 1.0, limits()),
                Cut::Whole => cache.load_mime(bytes, &mime, WHOLE, SCALE),
            };
            if still {
                let _ = image.wait();
            }
            Held::Image(image, size)
        }
    };
    pictures.held.insert(key, held);
}

/// Rune draws at most [`LONGEST`] a side. A whole page's screenshot can be
/// taller, so it is read under looser limits and scaled down to that.
fn limits() -> ImageLimits {
    ImageLimits::new()
        .with_max_source_side(u32::from(u16::MAX))
        .with_max_source_pixels(200_000_000)
        .with_max_source_alloc(800_000_000)
}

fn huge([w, h]: [f32; 2]) -> bool {
    w.max(h) > LONGEST || w * h > LONGEST * LONGEST
}

/// Whether it is an animation, whose thumbnail plays too.
fn moves(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(64)];
    head.starts_with(b"GIF8") || (head.starts_with(b"RIFF") && head.windows(4).any(|w| w == b"ANIM"))
}

/// The type and bytes of a `data:` URL, past its scheme.
fn decode(url: &str) -> Option<(String, Vec<u8>)> {
    let (head, body) = url.split_once(',')?;
    let (mime, bytes) = match head.strip_suffix(";base64") {
        Some(mime) => (mime, BASE64_STANDARD.decode(body).ok()?),
        None => (head, unescape(body)),
    };
    Some((mime.split(';').next()?.into(), bytes))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn only_a_plain_file_of_a_pictures_size_is_read() {
        let dir = std::env::temp_dir().join(format!("dray-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        std::fs::write(at("small.png"), b"hi").unwrap();
        std::fs::File::create(at("big.png"))
            .unwrap()
            .set_len(LARGEST + 1)
            .unwrap();
        std::os::unix::fs::symlink("/dev/zero", at("endless.png")).unwrap();
        let read = ["small.png", "big.png", "endless.png", "none.png"].map(|name| from_disk(&at(name)));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read, [Some(b"hi".to_vec()), None, None, None]);
    }

    #[test]
    fn a_data_url_gives_its_type_and_bytes() {
        assert_eq!(
            decode("image/png;base64,aGk="),
            Some(("image/png".into(), b"hi".to_vec()))
        );
        assert_eq!(decode("image/png;base64,***"), None);
        assert_eq!(decode("image/png"), None);
        assert_eq!(
            decode("image/svg+xml;utf8,<svg a='%23b'/>50%"),
            Some(("image/svg+xml".into(), b"<svg a='#b'/>50%".to_vec()))
        );
    }
}
