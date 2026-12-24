//! Pictures in a message. The `pictures` part is to own fetching them for the
//! whole app and has not landed: until it has, a file is read here, and a web
//! address waits for someone to [`supply`] it.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rune::{Image, ImageCache, ImageLimits, Pixels, probe_raster};
use ui_base::{App, json};

use crate::state::Reading;

/// The longest side a message shows a picture at, in points, and how many of
/// the file's pixels go to each.
const SHOWN: f32 = 768.0;
const SCALE: f32 = 2.0;
/// Files kept once no message on screen shows them.
const KEPT: usize = 60;
/// The largest file read off this machine's disk, in bytes.
const LARGEST: u64 = 64 << 20;

/// The pictures messages have asked for, by address.
#[derive(Default)]
pub struct Shelf {
    held: HashMap<String, Held>,
    /// How many messages on screen show each file.
    shown: HashMap<String, usize>,
    /// Files the server says are recordings.
    films: HashSet<String>,
    /// Moves whenever a picture arrives.
    pub version: u64,
    cache: Option<ImageCache>,
}

enum Held {
    File(File),
    Given(Picture),
}

/// A file, as last read.
#[derive(Default)]
struct File {
    /// It is being read, now.
    asking: bool,
    /// It has been read once, or could not be.
    landed: bool,
    /// What the bytes behind `image` hash to.
    hash: Option<u64>,
    image: Option<Decoded>,
    /// The picture before, drawn until `image` is ready.
    before: Option<Decoded>,
}

#[derive(Clone)]
struct Decoded {
    image: Image,
    /// Its own size, where it was scaled down and no longer tells.
    size: Option<[f32; 2]>,
}

impl Decoded {
    fn ready(&self) -> Option<Picture> {
        let size = self
            .size
            .or(self.image.intrinsic_size())
            .filter(|_| self.image.is_ready());
        size.map(|[w, h]| Picture::Ready {
            pixels: self.image.pixels().clone(),
            size: (w, h),
        })
    }
}

/// One picture, as far as it has come.
#[derive(Clone, Default)]
pub enum Picture {
    #[default]
    Loading,
    Failed,
    Ready {
        pixels: Pixels,
        size: (f32, f32),
    },
}

impl Shelf {
    /// The picture at `src`, as far as it has come.
    pub fn get(&self, src: &str) -> Picture {
        let file = match self.held.get(src) {
            None => return Picture::Loading,
            Some(Held::Given(picture)) => return picture.clone(),
            Some(Held::File(file)) => file,
        };
        match &file.image {
            None if file.landed => Picture::Failed,
            None => Picture::Loading,
            Some(now) if now.image.error().is_some() => Picture::Failed,
            Some(now) => now
                .ready()
                .or_else(|| file.before.as_ref().and_then(Decoded::ready))
                .unwrap_or_default(),
        }
    }

    /// Whether the file at `path` is known to be a recording.
    pub fn plays(&self, path: &str) -> bool {
        self.films.contains(path)
    }

    /// Makes room, once too many files are held that nothing shows.
    fn trim(&mut self) {
        let shown = &self.shown;
        let idle =
            |path: &String, held: &Held| matches!(held, Held::File(file) if !file.asking) && !shown.contains_key(path);
        if self.held.iter().filter(|(path, held)| idle(path, held)).count() > KEPT {
            self.held.retain(|path, held| !idle(path, held));
        }
    }
}

/// Puts `picture` where every message naming `src` finds it.
pub fn supply(app: &mut App, src: impl Into<String>, picture: Picture) {
    let reading = app.part_mut::<Reading>();
    reading.pictures.held.insert(src.into(), Held::Given(picture));
    reading.pictures.version += 1;
}

/// A message naming the file at `path` came on screen. It is read again if it
/// is held: an agent names a screenshot before taking it, and takes the next
/// one over it. What is held is drawn until then.
pub(crate) fn show(app: &mut App, path: &str) {
    let shelf = &mut app.part_mut::<Reading>().pictures;
    *shelf.shown.entry(path.into()).or_default() += 1;
    shelf.trim();
    match shelf
        .held
        .entry(path.into())
        .or_insert_with(|| Held::File(File::default()))
    {
        Held::File(file) if !file.asking => file.asking = true,
        _ => return,
    }
    let path = path.to_string();
    match app.handle() {
        Some(handle) => drop(std::thread::spawn(move || {
            let bytes = from_disk(&path);
            handle.update(move |app, _| landed_or_asked(app, path, bytes));
        })),
        None => landed_or_asked(app, path.clone(), from_disk(&path)),
    }
}

/// A message naming a video at `path` came on screen. The server says whether
/// it is one. A refusal is not kept, so a file written later still plays.
pub(crate) fn admit(app: &mut App, path: &str) {
    if app.part_mut::<Reading>().pictures.plays(path) {
        return;
    }
    let asked = path.to_string();
    app.call("read_file", json!({ "path": path }), move |app, reply, _| {
        if reply.is_ok_and(|body| body["kind"] == "video") {
            let shelf = &mut app.part_mut::<Reading>().pictures;
            shelf.films.insert(asked);
            shelf.version += 1;
        }
    });
}

/// The message that called [`show`] left the screen.
pub(crate) fn hide(app: &mut App, path: &str) {
    let shelf = &mut app.part_mut::<Reading>().pictures;
    if let Some(count) = shelf.shown.get_mut(path) {
        *count -= 1;
        if *count == 0 {
            shelf.shown.remove(path);
        }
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

/// Asks the server for a file that is not on this machine.
fn landed_or_asked(app: &mut App, path: String, bytes: Option<Vec<u8>>) {
    if bytes.is_some() {
        return land(app, &path, bytes);
    }
    app.call("read_file", json!({ "path": path }), move |app, reply, _| {
        let body = reply.unwrap_or_default();
        let url = body["dataUrl"].as_str().and_then(|u| u.split_once(";base64,"));
        land(app, &path, url.and_then(|(_, body)| BASE64_STANDARD.decode(body).ok()));
    });
}

fn land(app: &mut App, path: &str, bytes: Option<Vec<u8>>) {
    let handle = app.handle();
    let still = handle.is_none();
    let shelf = &mut app.part_mut::<Reading>().pictures;
    let Some(Held::File(file)) = shelf.held.get_mut(path) else {
        return;
    };
    file.asking = false;
    let first = !std::mem::replace(&mut file.landed, true);
    // One gone since stays as it was last seen.
    let Some(bytes) = bytes else {
        shelf.version += u64::from(first);
        return;
    };
    let mut hash = std::hash::DefaultHasher::new();
    bytes.hash(&mut hash);
    let hash = Some(hash.finish());
    if file.hash == hash {
        return;
    }
    shelf.version += 1;
    let cache = shelf.cache.get_or_insert_with(|| {
        ImageCache::new(Arc::new(move || {
            if let Some(handle) = &handle {
                handle.update(|app, _| app.part_mut::<Reading>().pictures.version += 1);
            }
        }))
    });
    let now = decode(cache, bytes.into());
    // A snapshot has nobody to draw it again when the picture is in.
    if still {
        let _ = now.image.wait();
    }
    let drawn = file.image.take().filter(|i| i.image.is_ready());
    file.before = drawn.or(file.before.take());
    (file.image, file.hash) = (Some(now), hash);
}

fn decode(cache: &ImageCache, bytes: Arc<[u8]>) -> Decoded {
    // A whole page's screenshot is taller than Rune takes unasked.
    let limits = ImageLimits::new()
        .with_max_source_side(u32::from(u16::MAX))
        .with_max_source_pixels(200_000_000)
        .with_max_source_alloc(800_000_000);
    let size = probe_raster(&bytes, limits).ok();
    let size = size.map(|i| i.upright_size.unwrap_or(i.encoded_size).map(|px| px as f32));
    let image = match size {
        Some([w, h]) if w.max(h) > SHOWN * SCALE && !moves(&bytes) => {
            cache.load_scaled_with_limits(bytes, SHOWN, SCALE, limits)
        }
        _ => cache.load(bytes),
    };
    Decoded { image, size }
}

/// Whether it is an animation, which scaling would stop.
fn moves(bytes: &[u8]) -> bool {
    if let Some(webp) = bytes.strip_prefix(b"RIFF") {
        return webp.get(8..12) == Some(b"VP8X") && webp.get(16).is_some_and(|flags| flags & 2 != 0);
    }
    if let Some(mut chunks) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        // An animation says so ahead of its first pixels.
        while let Some((head, rest)) = chunks.split_first_chunk::<8>() {
            let [a, b, c, d, name @ ..] = head;
            match name {
                b"acTL" => return true,
                b"IDAT" => return false,
                _ => {}
            }
            let len = u32::from_be_bytes([*a, *b, *c, *d]) as usize;
            chunks = rest.get(len.saturating_add(4)..).unwrap_or_default();
        }
    }
    bytes.starts_with(b"GIF8")
}

#[cfg(test)]
mod tests {
    use super::moves;

    #[test]
    fn an_animation_is_told_by_its_header() {
        let chunk = |name: &[u8], len: usize| {
            let mut out = (len as u32).to_be_bytes().to_vec();
            out.extend(name);
            out.extend(vec![0; len + 4]);
            out
        };
        let png = |names: &[&[u8]]| {
            let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
            names.iter().for_each(|name| out.extend(chunk(name, 13)));
            out
        };
        let webp = |flags: u8| [&b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0"[..], &[flags, 0, 0, 0]].concat();
        assert!(moves(b"GIF89a"));
        assert!(moves(&png(&[b"IHDR", b"iCCP", b"acTL", b"IDAT"])));
        assert!(!moves(&png(&[b"IHDR", b"IDAT", b"acTL"])));
        assert!(moves(&webp(0x22)), "with a colour profile");
        assert!(!moves(&webp(0x20)));
        assert!(!moves(b"\x89PNG\r\n\x1a\n\xff\xff\xff\xffIHDR"));
    }
}
