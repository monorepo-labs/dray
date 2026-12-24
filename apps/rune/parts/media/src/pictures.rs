//! A picture's bytes and pixels, small for a thumbnail and whole for the viewer.
//!
//! PARTS.md's "pictures" is to own loading for the whole app, its budget and
//! its remembered sizes. Until it is in, this is what the viewer needs of it.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rune::{Image, ImageCache};
use ui_base::{App, json};

use crate::State;

/// The longest side a thumbnail is decoded to, in points. An 80px tile crops
/// a wide screenshot to its height, so it needs more than its own size.
const THUMB: f32 = 160.0;
/// How large a drawing with no size of its own is rasterized.
const WHOLE: f32 = 1024.0;
const SCALE: f32 = 2.0;
/// Small pictures kept, at under half a megabyte each.
const KEPT: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cut {
    Thumb,
    Whole,
}

#[derive(Default)]
pub struct Pictures {
    cache: Option<ImageCache>,
    held: HashMap<(Cut, String), Held>,
}

enum Held {
    Asking,
    Failed,
    Image(Image),
}

/// What there is to draw.
pub enum Drawn<'a> {
    Pending,
    Failed,
    Ready(&'a Image),
}

impl Pictures {
    pub fn get(&self, cut: Cut, src: &str) -> Drawn<'_> {
        match self.held.get(&(cut, src.to_string())) {
            Some(Held::Image(i)) if i.error().is_some() => Drawn::Failed,
            Some(Held::Image(i)) if i.is_ready() => Drawn::Ready(i),
            Some(Held::Failed) => Drawn::Failed,
            _ => Drawn::Pending,
        }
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
        Some(Held::Image(_)) => {}
        _ => {
            if cut == Cut::Thumb && pictures.held.keys().filter(|(c, _)| *c == Cut::Thumb).count() >= KEPT {
                pictures
                    .held
                    .retain(|(c, _), h| *c == Cut::Whole || matches!(h, Held::Asking));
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
            let bytes = std::fs::read(&path).ok();
            handle.update(move |app, _| landed_or_asked(app, key, bytes));
        })),
        None => landed_or_asked(app, key, std::fs::read(&path).ok()),
    }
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
            let image = match key.0 {
                Cut::Thumb => cache.load_scaled(bytes, THUMB, SCALE),
                Cut::Whole => cache.load_mime(bytes, &mime, WHOLE, SCALE),
            };
            if still {
                let _ = image.wait();
            }
            Held::Image(image)
        }
    };
    pictures.held.insert(key, held);
}

/// The type and bytes of a `data:` URL, past its scheme.
fn decode(url: &str) -> Option<(String, Vec<u8>)> {
    let (head, body) = url.split_once(',')?;
    let mime = head.strip_suffix(";base64")?;
    Some((mime.into(), BASE64_STANDARD.decode(body).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_url_gives_its_type_and_bytes() {
        assert_eq!(
            decode("image/png;base64,aGk="),
            Some(("image/png".into(), b"hi".to_vec()))
        );
        assert_eq!(decode("image/png;base64,***"), None);
        assert_eq!(decode("image/png"), None);
    }
}
