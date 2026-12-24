//! `TrackerIcon.tsx`: a tracker's mark. The built-in ones' own glyphs, a
//! plugin's from its folder, and its first letter where it ships none.
//!
//! A stand-in for the `icons` job's, which has no `TrackerIcon` yet.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use rune::{El, Image, ImageCache, SurfaceFit, el, icon, row, text};
use ui_base::icons::dray;
use ui_base::{App, type_};

use crate::data::Trackers;
use crate::market::Market;

/// The plugins' marks, by the `data:` URL each came as.
#[derive(Default)]
struct Marks {
    cache: Option<ImageCache>,
    held: HashMap<String, Image>,
}

const SIZE: f32 = 16.0;

/// Decodes every mark the trackers and the marketplace brought. Drawing one
/// changes nothing, so this runs as they land.
pub fn load(app: &mut App) {
    let mut urls: Vec<String> = Vec::new();
    if let Some(view) = app.part::<Trackers>().and_then(|t| t.view.as_ref()) {
        urls.extend(view.plugins.iter().filter_map(|p| p.icon.clone()));
    }
    if let Some(list) = app.part::<Market>().and_then(|m| m.listings.as_ref()) {
        let trackers = list.iter().filter(|l| l.kind == "issues");
        urls.extend(trackers.filter_map(|l| l.icon.clone()));
    }
    let handle = app.handle();
    let marks = app.part_mut::<Marks>();
    marks.held.retain(|url, _| urls.contains(url));
    let cache = marks.cache.get_or_insert_with(|| {
        ImageCache::new(Arc::new(move || {
            if let Some(handle) = &handle {
                handle.update(|_, _| {});
            }
        }))
    });
    for url in urls {
        if marks.held.contains_key(&url) {
            continue;
        }
        if let Some(bytes) = bytes(&url) {
            marks.held.insert(url, cache.load_scaled(bytes, SIZE, 3.0));
        }
    }
}

/// What a base64 `data:` URL holds, the one kind the server sends.
fn bytes(url: &str) -> Option<Vec<u8>> {
    let (head, body) = url.strip_prefix("data:")?.split_once(',')?;
    head.ends_with(";base64")
        .then(|| base64::engine::general_purpose::STANDARD.decode(body).ok())?
}

/// `listed` is the marketplace's copy, for a plugin not installed yet. A glyph
/// or a letter goes through `tint`, since ink is not inherited here.
pub fn mark(app: &App, id: &str, listed: Option<&str>, tint: impl Fn(El) -> El) -> El {
    let glyph = match id {
        "linear" => Some(&dray::LINEAR),
        "github" => Some(&dray::GIT_HUB),
        "gitlab" => Some(&dray::GIT_LAB),
        _ => None,
    };
    if let Some(glyph) = glyph {
        return tint(icon(glyph, SIZE));
    }
    let trackers = app.part::<Trackers>();
    let url = trackers.and_then(|t| t.plugin(id)?.icon.as_deref()).or(listed);
    if let Some(image) = url.and_then(|url| app.part::<Marks>()?.held.get(url)) {
        return el().size(SIZE, SIZE).pixels_fit(image.pixels(), SurfaceFit::Fit);
    }
    // An image that hasn't decoded leaves its room, as an `img` does.
    if url.is_some() {
        return el().size(SIZE, SIZE);
    }
    let name = trackers.map_or_else(|| id.into(), |t| t.name(id));
    let letter = name.chars().next().map(|c| c.to_uppercase().to_string());
    row()
        .size(SIZE, SIZE)
        .center()
        .a11y_hidden()
        .child(tint(text(letter.unwrap_or_default()).font(type_::medium(type_::XS))))
}
