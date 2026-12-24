//! The pictures and videos of a highlight, off the feed's own URLs. Only for
//! this part, until `ui-pictures` loads any picture for everyone.

use std::collections::HashMap;
use std::sync::Arc;

use rune::{El, GpuBudget, Image, ImageCache, Player, SurfaceFit, el};
use ui_base::App;
use ui_updates::changelog::{Announcement, Media, MediaKind};

/// Room for a page of pictures, off-screen ones included.
const PICTURE_BYTES: u64 = 128 << 20;

#[derive(Default)]
struct Held {
    images: Option<ImageCache>,
    by_url: HashMap<String, Loaded>,
}

enum Loaded {
    Image(Image),
    Video(Player),
}

/// Every picture `found` draws, bar the ones the page draws itself.
pub fn wanted(found: &Announcement) -> Vec<Media> {
    let media: Vec<_> = match found {
        Announcement::Card { release, .. } => {
            let mut items = release.sections.iter().flat_map(|s| &s.items);
            items.find_map(|i| i.media.first()).into_iter().collect()
        }
        Announcement::Highlights { highlights, .. } => highlights
            .iter()
            .filter_map(|h| h.item.media.first())
            .filter(|m| !crate::faces::is_live(&m.url))
            .collect(),
    };
    media.into_iter().cloned().collect()
}

/// Starts `media` loading. A snapshot reads a path on this disk, whole, before
/// it draws.
pub fn load(app: &mut App, media: Media) {
    let live = app.handle().is_some();
    if media.kind == MediaKind::Video {
        let player = if live {
            Player::url(media.url.as_str())
        } else {
            Player::file(&media.url)
        };
        player.set_looping(true);
        player.set_muted(true);
        player.play();
        let held = app.part_mut::<Held>();
        held.by_url.insert(media.url, Loaded::Video(player));
        return;
    }
    if !live {
        match std::fs::read(&media.url) {
            Ok(bytes) => land(app, media.url, bytes),
            Err(e) => log::warn!("{}: {e}", media.url),
        }
        return;
    }
    let url = media.url.clone();
    let fetch = async move {
        let got = dray_core::http().get(&url).send().await?.error_for_status()?;
        got.bytes().await
    };
    ui_updates::run_async(app, fetch, move |app, got, _| match got {
        Ok(bytes) => land(app, media.url, bytes.to_vec()),
        Err(e) => log::info!("a changelog picture: {e}"),
    });
}

fn land(app: &mut App, url: String, bytes: Vec<u8>) {
    // The reader can have closed What's New while it was on its way.
    if app.handle().is_some() && crate::shown(app).is_none() {
        return;
    }
    let handle = app.handle();
    // Without one, a big picture scrolled off the page is let go of and never
    // comes back.
    ImageCache::set_gpu_budget(Some(GpuBudget {
        resident: PICTURE_BYTES,
        volatile: 0,
    }));
    let held = app.part_mut::<Held>();
    let images = held.images.get_or_insert_with(|| match handle.clone() {
        Some(handle) => ImageCache::new(Arc::new(move || handle.update(|_, _| {}))),
        None => ImageCache::new(Arc::new(|| {})),
    });
    let image = images.load(bytes);
    if handle.is_none() {
        let _ = image.wait();
    }
    held.by_url.insert(url, Loaded::Image(image));
}

/// Lets go of every picture, and stops every video.
pub fn forget(app: &mut App) {
    // It holds for every picture in the process, so only while these are up.
    ImageCache::set_gpu_budget(None);
    *app.part_mut::<Held>() = Held::default();
}

/// `media` at 16:9, covering its box. White until it has arrived.
pub fn view(app: &App, media: &Media, width: f32) -> El {
    let frame = el().w(width).h(width * 9.0 / 16.0);
    let held = app.part::<Held>().and_then(|h| h.by_url.get(&media.url));
    let frame = match held {
        Some(Loaded::Image(image)) => frame.pixels_fit(image.pixels(), SurfaceFit::Fill),
        Some(Loaded::Video(player)) => frame.video(player, SurfaceFit::Fill),
        None => frame,
    };
    match media.alt.as_str() {
        "" => frame,
        alt => frame.role("img").label(alt),
    }
}
