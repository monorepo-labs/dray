//! The pictures and recordings of a post, under its words.

use rune::{Cursor, El, Tx, el, row};
use ui_base::kit::focus_ring;
use ui_base::{Action, App, Place, Shown, radius};
use ui_pictures::{Picture, Room, ask, placed, shown};

use crate::view::WIDE;

/// The most a picture among several, or one taller than it is wide, takes of the
/// page: a chat's own (`parts/bot-chat`).
const TALL: f32 = 288.0;
const GAP: f32 = 6.0;

fn picture(item: &Shown) -> Picture {
    match item.src.starts_with("http") || item.src.starts_with("data:") {
        true => Picture::url(&item.src),
        false => Picture::file(&item.src),
    }
}

/// What `items` look like in post `key`: one alone as wide as the words, and
/// several side by side. None where nothing is left to show.
pub fn draw(app: &App, key: &str, items: &[Shown]) -> Option<El> {
    let alone = items.len() == 1;
    let tiles: Vec<El> = items
        .iter()
        .enumerate()
        .filter_map(|(at, item)| match item.video {
            true => recording(app, key, items, at),
            false => Some(tile(app, key, items, at, alone)),
        })
        .collect();
    let line = row().key("media").w_full().flex_wrap().items_start().gap(GAP);
    (!tiles.is_empty()).then(|| line.children(tiles))
}

/// Nothing until its file is known to be a recording.
fn recording(app: &App, key: &str, items: &[Shown], at: usize) -> Option<El> {
    let src = &items[at].src;
    if !ui_markdown::video(app, src) {
        let asks = el().key(format!("ask/{at}")).absolute(0.0, 0.0);
        return Some(ui_markdown::watch_video(asks, src));
    }
    let player = app.draw(Place::Player(&format!("feed/{key}"), items, at))?;
    Some(row().key(format!("play/{at}")).max_w_full().mt(-6.0).child(player))
}

/// Its size for a picture `w` by `h`: no larger than it is, and to scale.
fn fitted((w, h): (f32, f32), alone: bool) -> (f32, f32) {
    let wide = w.min(WIDE);
    let tall = if alone && w >= h { f32::INFINITY } else { TALL };
    let scale = (wide / w).min(tall / h);
    ((w * scale).round().max(1.0), (h * scale).round().max(1.0))
}

fn tile(app: &App, key: &str, items: &[Shown], at: usize, alone: bool) -> El {
    let (picture, id) = (picture(&items[at]), format!("feed/{key}/{at}"));
    let drawn = shown(app, &picture.key);
    let Some(size) = drawn.size else {
        // It takes its room once it has said how large it is.
        let asks = ask(&id, &picture, Room::Within(WIDE, WIDE));
        return el().key(id).absolute(0.0, 0.0).child(asks);
    };
    if drawn.failed {
        return el().key(id).absolute(0.0, 0.0);
    }
    let (w, h) = fitted((size.w as f32, size.h as f32), alone);
    let corner = if alone { radius::XXL } else { radius::LG };
    let look = app.look();
    let frame = el().size(w, h).radius(corner).clip_rounded(corner);
    let frame = match drawn.layers() {
        Some(layers) => layers.on(frame, None, corner),
        None => frame.fill(ui_base::fade(look.c.muted, 0.5)),
    };
    let ring = el()
        .absolute(0.0, 0.0)
        .size(w, h)
        .radius(corner)
        .border(1.0, look.c.hairline_strong)
        .inert();
    let frame = placed(frame, &id, &picture, Room::Within(w, h)).child(ring);
    let (set, name) = (items.to_vec(), items[at].name.clone());
    focus_ring(look, frame)
        .key(id)
        .role("button")
        .label(name)
        .cursor(Cursor::ZoomIn)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let items = set.clone();
            app.act(Action::ViewMedia { items, at }, tx);
        })
}

#[cfg(test)]
mod tests {
    use super::fitted;

    #[test]
    fn a_picture_fills_the_words_width_and_never_the_page() {
        assert_eq!(fitted((1600.0, 900.0), true), (520.0, 293.0));
        assert_eq!(fitted((900.0, 1800.0), true), (144.0, 288.0));
        assert_eq!(fitted((120.0, 80.0), true), (120.0, 80.0));
        assert_eq!(fitted((1600.0, 900.0), false), (512.0, 288.0));
    }
}
