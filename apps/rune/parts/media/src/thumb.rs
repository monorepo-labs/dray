//! A picture's or a recording's thumbnail (`Thumb` in `ImageLightbox.tsx`).

use rune::{Color, El, Icon, SurfaceFit, Transition, el, icon};
use ui_base::{App, MediaItem};

use crate::clips;
use crate::pictures::{self, Cut, Drawn};
use crate::{pulse, state};

/// Lucide's play and pause with `fill-current`, which the generated set leaves hollow.
pub static PLAY: Icon = Icon::svg(
    "media-play",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"></path></svg>"##,
);
pub static PAUSE: Icon = Icon::svg(
    "media-pause",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="14" y="3" width="5" height="18" rx="1"></rect><rect x="5" y="3" width="5" height="18" rx="1"></rect></svg>"##,
);

/// `bg-black/55 backdrop-blur-sm`, which every control over a picture sits on.
pub fn backing(e: El) -> El {
    e.fill(Color::BLACK.alpha(0.55)).backdrop_blur(8.0)
}

/// The key a recording's still is held under: one for a message's tiles, one for the strip's.
pub fn clip_key(of: &str, src: &str) -> String {
    format!("{of}/{src}")
}

/// Starts reading what [`thumb`] draws.
pub fn want(app: &mut App, of: &str, item: &MediaItem) {
    if item.video {
        clips::mount(app, &clip_key(of, &item.src), &item.src);
    } else {
        pictures::read(app, Cut::Thumb, &item.src);
    }
}

/// Fills its box, cropped, a pulsing box standing in until it arrives. One that
/// never will stops pulsing.
pub fn thumb(app: &App, of: &str, item: &MediaItem, corner: f32) -> El {
    let fill = || el().w_full().h_full().radius(corner).transition(Transition::none());
    let waiting = || pulse().w_full().h_full().radius(corner).fill(app.look().c.muted);
    if !item.video {
        return match state(app).pictures.get(Cut::Thumb, &item.src) {
            Drawn::Pending => waiting(),
            Drawn::Failed => fill(),
            Drawn::Ready(image) => fill().pixels_fit(image.pixels(), SurfaceFit::Fill),
        };
    }
    let clips = &state(app).clips;
    let picture = match clips.get(&clip_key(of, &item.src)) {
        Some(clips::Clip::Asking) | None => waiting(),
        Some(_) => match clips.player(&clip_key(of, &item.src)) {
            Some(player) if player.natural_size().is_none() => waiting().video(player, SurfaceFit::Fill),
            Some(player) => fill().video(player, SurfaceFit::Fill),
            None => fill(),
        },
    };
    let mark = backing(el())
        .size(24.0, 24.0)
        .radius(12.0)
        .center()
        .child(icon(&PLAY, 12.0).color(Color::WHITE).offset(1.0, 0.0));
    fill().child(picture).child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(mark),
    )
}
