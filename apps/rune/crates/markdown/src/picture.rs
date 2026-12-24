//! Pictures in a message. Fetching them is the `pictures` part's work, which
//! has not landed: until it has, a file on this machine is read here and any
//! other address waits for someone to [`supply`] it.

use std::collections::HashMap;
use std::sync::Arc;

use rune::{Image, ImageCache, Pixels};
use ui_base::App;

use crate::state::Reading;

/// The pictures messages have asked for, by address.
#[derive(Default)]
pub struct Shelf {
    held: HashMap<String, Held>,
    /// Moves whenever a picture arrives.
    pub version: u64,
    cache: Option<ImageCache>,
}

enum Held {
    Read(Image),
    Given(Picture),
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
        match self.held.get(src) {
            None => Picture::Loading,
            Some(Held::Given(picture)) => picture.clone(),
            Some(Held::Read(image)) if image.error().is_some() => Picture::Failed,
            Some(Held::Read(image)) => match image.size() {
                Some([w, h]) => Picture::Ready {
                    pixels: image.pixels().clone(),
                    size: (w as f32, h as f32),
                },
                None => Picture::Loading,
            },
        }
    }
}

/// Puts `picture` where every message naming `src` finds it.
pub fn supply(app: &mut App, src: impl Into<String>, picture: Picture) {
    let reading = app.part_mut::<Reading>();
    reading.pictures.held.insert(src.into(), Held::Given(picture));
    reading.pictures.version += 1;
}

/// Starts reading the file at `path`, unless it has been asked for.
pub(crate) fn read(app: &mut App, path: &str) {
    let handle = app.handle();
    let wait = handle.is_none();
    let reading = app.part_mut::<Reading>();
    if reading.pictures.held.contains_key(path) {
        return;
    }
    let cache = reading.pictures.cache.get_or_insert_with(|| {
        ImageCache::new(Arc::new(move || {
            if let Some(handle) = &handle {
                handle.update(|app, _| app.part_mut::<Reading>().pictures.version += 1);
            }
        }))
    });
    let image = cache.file(path, 0.0, 1.0);
    // A snapshot has nobody to draw it again when the file is in.
    if wait {
        let _ = image.wait();
    }
    reading.pictures.held.insert(path.into(), Held::Read(image));
    reading.pictures.version += 1;
}
