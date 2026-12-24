//! The attachment list's 24px pictures (`lib/thumbnail.ts`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rune::{El, Image, ImageCache, SurfaceFit, Thumbnails, el};

/// A list row's square, in points.
pub const SIZE: f32 = 24.0;
/// Pixels to a point: enough for any screen, and still a few KB each.
const SCALE: f32 = 2.0;
/// Past a recording's start, where its first frame is.
const FIRST_FRAME: f64 = 0.1;

/// How long one may take before its place is left empty.
const PATIENCE: Duration = Duration::from_secs(8);

enum Thumb {
    Picture(Image),
    Frame(Thumbnails),
}

/// The pictures drawn now. Let go with the list, which frees them.
#[derive(Default)]
pub struct Thumbs {
    cache: Option<ImageCache>,
    held: HashMap<String, (Thumb, Instant)>,
}

impl Thumbs {
    /// Holds a thumbnail of each `(src, video)` and no other. `wake` redraws as they land.
    pub fn keep(&mut self, wanted: &[(String, bool)], wake: Arc<dyn Fn() + Send + Sync>) {
        self.held.retain(|src, _| wanted.iter().any(|(w, _)| w == src));
        for (src, video) in wanted {
            if self.held.contains_key(src) {
                continue;
            }
            let thumb = if *video {
                let frame = Thumbnails::request(src.as_str()).at(FIRST_FRAME);
                Thumb::Frame(frame.max_size((SIZE * SCALE) as u32 * 2).waker(wake.clone()).start())
            } else {
                let cache = self.cache.get_or_insert_with(|| ImageCache::new(wake.clone()));
                Thumb::Picture(if let Some(bytes) = inline(src) {
                    cache.load_resized(bytes, [SIZE; 2], SCALE, SurfaceFit::Fill)
                } else if src.starts_with('/') || !src.contains("://") {
                    cache.file_resized(src, [SIZE; 2], SCALE, SurfaceFit::Fill)
                } else {
                    cache.url(src, SIZE, SCALE)
                })
            };
            self.held.insert(src.clone(), (thumb, Instant::now()));
        }
    }

    pub fn clear(&mut self) {
        self.held.clear();
    }

    /// The picture, and whether it is still on its way. One that will never come
    /// is neither, which stops the pulse.
    pub fn draw(&self, src: &str) -> (Option<El>, bool) {
        let fill = |pixels| {
            el().absolute(0.0, 0.0)
                .size(SIZE, SIZE)
                .radius(4.0)
                .pixels_fit(pixels, SurfaceFit::Fill)
        };
        let Some((thumb, asked)) = self.held.get(src) else {
            return (None, true);
        };
        let waiting = asked.elapsed() < PATIENCE;
        match thumb {
            Thumb::Picture(image) if image.size().is_some() => (Some(fill(image.pixels())), false),
            Thumb::Picture(image) => (None, waiting && image.error().is_none()),
            Thumb::Frame(frames) => match frames.frame(0).filter(|f| f.size().is_some()) {
                Some(frame) => (Some(fill(frame.pixels())), false),
                None => (None, waiting && !frames.is_done()),
            },
        }
    }
}

/// The bytes of a `data:` address, which a picture the server could not file has.
fn inline(src: &str) -> Option<Vec<u8>> {
    let (_, body) = src.strip_prefix("data:")?.split_once(";base64,")?;
    BASE64_STANDARD.decode(body).ok()
}
