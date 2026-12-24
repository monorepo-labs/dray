//! The picture or video of a highlight, off the feed's own URL.

use std::collections::HashMap;

use rune::{El, Player, SurfaceFit, el};
use ui_base::App;
use ui_pictures::Picture;
use ui_updates::changelog::{Announcement, Media, MediaKind};

/// Every video on screen, by its URL. They play from when What's New opens.
#[derive(Default)]
struct Videos(HashMap<String, Player>);

/// What each card of `found` shows: the first of its media.
fn drawn(found: &Announcement) -> Vec<&Media> {
    match found {
        Announcement::Card { release, .. } => {
            let mut items = release.sections.iter().flat_map(|s| &s.items);
            items.find_map(|i| i.media.first()).into_iter().collect()
        }
        Announcement::Highlights { highlights, .. } => highlights.iter().filter_map(|h| h.item.media.first()).collect(),
    }
}

/// Starts the videos `found` shows, looping and muted.
pub fn play(app: &mut App, found: &Announcement) {
    for media in drawn(found).into_iter().filter(|m| m.kind == MediaKind::Video) {
        let player = Player::url(media.url.as_str());
        player.set_looping(true);
        player.set_muted(true);
        player.play();
        app.part_mut::<Videos>().0.insert(media.url.clone(), player);
    }
}

/// Stops every video.
pub fn stop(app: &mut App) {
    app.part_mut::<Videos>().0.clear();
}

/// `media` at 16:9, covering its box. White until it has arrived.
pub fn view(app: &App, media: &Media, width: f32) -> El {
    let frame = el().w(width).h(width * 9.0 / 16.0);
    let frame = match media.kind {
        MediaKind::Image => {
            let picture = Picture::url(&media.url);
            ui_pictures::cover(app, "whats-new", None, &picture, frame)
        }
        MediaKind::Video => match app.part::<Videos>().and_then(|v| v.0.get(&media.url)) {
            Some(player) => frame.video(player, SurfaceFit::Fill),
            None => frame,
        },
    };
    match media.alt.as_str() {
        "" => frame,
        alt => frame.role("img").label(alt),
    }
}
