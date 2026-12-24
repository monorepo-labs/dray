//! A picture's or a recording's thumbnail (`Thumb` in `ImageLightbox.tsx`).

use rune::{Color, El, Icon, SurfaceFit, Transition, el, icon};
use ui_base::{App, Shown};

use crate::pictures::{self, Cut, Drawn};
use crate::{clips, film};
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
pub fn want(app: &mut App, of: &str, item: &Shown) {
    if item.video {
        clips::mount(app, &clip_key(of, &item.src), &item.src);
    } else {
        pictures::read(app, Cut::Thumb, &item.src);
    }
}

/// Fills its box, cropped, a pulsing box standing in until it arrives. One that
/// never will stops pulsing.
pub fn thumb(app: &App, of: &str, item: &Shown, corner: f32) -> El {
    let size = |e: El| e.w_full().h_full().radius(corner);
    let fill = || size(el()).transition(Transition::none());
    let waiting = || size(pulse()).fill(app.look().c.muted);
    if !item.video {
        return match state(app).pictures.get(Cut::Thumb, &item.src) {
            Drawn::Pending => waiting(),
            Drawn::Failed => fill(),
            Drawn::Ready(image, _) => fill().pixels_fit(image.pixels(), SurfaceFit::Fill),
        };
    }
    let (clips, key) = (&state(app).clips, clip_key(of, &item.src));
    let player = clips.player(&key);
    let ready = clips.broken(&item.src) || player.is_some_and(|p| p.natural_size().is_some());
    let frame = player.map(|p| film::show(el().w_full().h_full().radius(corner), p, SurfaceFit::Fill));
    let mark = backing(el())
        .size(24.0, 24.0)
        .radius(12.0)
        .center()
        .child(icon(&PLAY, 12.0).color(Color::WHITE).offset(1.0, 0.0));
    let tile = if ready { fill() } else { waiting() };
    tile.children(frame).child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(mark),
    )
}
