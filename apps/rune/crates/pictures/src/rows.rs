//! The rows that show pictures: beside a prompt, under a tool call, over a
//! folded stretch of work, and in a message's text (`ImageRow.tsx`,
//! `MediaRow.tsx`, `ImageGallery.tsx`, `ProofImage.tsx`).
//!
//! `id` names the row on the page, and must differ from every other row's.

use rune::{
    Beat, Cursor, Easing, El, Icon, MotionIntent, Sequence, SurfaceFit, Transition, Tx, col, el, icon, row, text,
};
use ui_base::theme::Theme;
use ui_base::{App, Place, fade, radius, type_};

use crate::cache::View;
use crate::load::{self, Drawing, copy_failed, copy_id, shown};
use crate::thumbnail::still;
use crate::viewer::{MediaSet, Viewer};
use crate::{Media, Picture, Room, Root, Size, near};

/// Drawn before the rest fold into a count. Three is what fits beside a bubble
/// without the pictures outweighing the sentence they were sent with.
const MAX_SHOWN: usize = 3;
/// `gap-1.5`, between the pictures of any row.
const GAP: f32 = 6.0;
/// `size-20`.
const TILE: f32 = 80.0;

/// Lucide's play with `fill-current`, which the shared set has only the outline of.
static PLAY: Icon = Icon::svg(
    "lucide-play-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"></path></svg>"##,
);

/// Which way a row of pictures is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The reader's own: small squares hanging off the right like their bubble,
    /// since they know what they just picked.
    Sent,
    /// The agent's: whole and tall enough to read, since the reader has not seen
    /// them and nobody can guess which part a crop may lose.
    Returned,
}

/// How a picture is cut to its place.
#[derive(Clone, Copy)]
enum Shape {
    /// A square it fills, cropped.
    Tile { side: f32 },
    /// Its own shape, scaled down to fit both caps.
    Whole { max_w: f32, max_h: f32 },
}

impl Shape {
    /// What there is inside its `border`.
    fn room(self, border: f32) -> Room {
        let inside = |n: f32| n - border * 2.0;
        match self {
            Shape::Tile { side } => Room::Square(inside(side)),
            Shape::Whole { max_w, max_h } => Room::Within(inside(max_w), inside(max_h)),
        }
    }
}

struct Frame {
    shape: Shape,
    border: f32,
    corner: f32,
    /// `hover:opacity-90`, on the hover of the button round it.
    dims: bool,
}

/// The pictures sent with a prompt, or that a tool returned. `None` for none.
pub fn image_row(app: &App, id: &str, root: Option<&Root>, pictures: &[Picture], side: Side) -> Option<El> {
    if pictures.is_empty() {
        return None;
    }
    let look = app.look();
    let sent = side == Side::Sent;
    let hidden = pictures.len().saturating_sub(MAX_SHOWN);
    let more = format!("{hidden} more image{}", if hidden > 1 { "s" } else { "" });
    let items: Vec<Media> = pictures.iter().cloned().map(Media::Picture).collect();
    let frame = Frame {
        shape: match side {
            Side::Sent => Shape::Tile { side: TILE },
            Side::Returned => Shape::Whole {
                max_w: f32::INFINITY,
                max_h: 320.0,
            },
        },
        // A hairline keeps a white screenshot off a white page.
        border: if sent { 0.5 } else { 1.0 },
        corner: radius::MD,
        dims: true,
    };
    let shown = pictures.iter().take(MAX_SHOWN).enumerate().map(|(i, picture)| {
        let id = format!("{id}/{i}");
        let held = holder(app, picture, &frame).child(picture_box(app, &id, root, picture, &frame, !sent));
        opens(held, &id, &items, i)
            .cursor(Cursor::ZoomIn)
            .label(picture.label())
    });
    let mut line = row().max_w_full().flex_wrap().gap(GAP).children(shown);
    if hidden > 0 && sent {
        let label = format!("Show {more}");
        line = line.child(opens(count_tile(look, hidden), &format!("{id}/more"), &items, MAX_SHOWN).label(label));
    }
    let line = if sent { line.justify_end() } else { line.w_full() };
    // Beside pictures each of its own shape, a tile would have no size to take.
    let rest = (hidden > 0 && !sent).then(|| {
        let words = text(format!("+{more}"))
            .font(type_::CHAT)
            .color(look.c.muted_foreground)
            .group_color(look.c.foreground);
        opens(row().child(words), &format!("{id}/more"), &items, MAX_SHOWN)
    });
    let column = col().gap(GAP).child(line).children(rest);
    Some(if sent {
        column.max_w_full().items_end()
    } else {
        column.w_full().items_start()
    })
}

/// What a folded stretch of work made, lifted out from behind its one line. One
/// thing draws as its own row would; more are square tiles, since a stretch can
/// hold a dozen screenshots. `None` for none.
pub fn media_row(app: &App, id: &str, root: Option<&Root>, media: &[Media]) -> Option<El> {
    match media {
        [] => return None,
        [Media::Picture(only)] => {
            return image_row(app, id, root, std::slice::from_ref(only), Side::Returned);
        }
        [only @ Media::Video(_)] => return app.draw(Place::Player(id, &[only.shown()], 0)),
        _ => {}
    }
    let look = app.look();
    let tiles = media.iter().take(MAX_SHOWN).enumerate().map(|(i, item)| {
        let id = format!("{id}/{i}");
        let does = if item.picture().is_some() { "Open" } else { "Play" };
        // Inside a 1px border.
        let still = thumb(app, &id, root, item, TILE - 2.0);
        let tile = el()
            .size(TILE, TILE)
            .padding(1.0)
            .border(1.0, look.c.border)
            .radius(radius::MD)
            .group_opacity(1.0, 0.9)
            .child(
                el().size(TILE - 2.0, TILE - 2.0)
                    .clip_rounded(radius::MD - 1.0)
                    .child(still),
            );
        opens(row().child(tile), &id, media, i)
            .cursor(Cursor::ZoomIn)
            .label(format!("{does} {}", item.name()))
    });
    let hidden = media.len().saturating_sub(MAX_SHOWN);
    let more = (hidden > 0).then(|| {
        let tile = count_tile(look, hidden);
        opens(tile, &format!("{id}/more"), media, MAX_SHOWN).label(format!("Show {hidden} more"))
    });
    let line = row().max_w_full().flex_wrap().gap(GAP);
    Some(line.children(tiles).children(more))
}

/// A run of pictures in a message's text, side by side and wrapping: stacked,
/// four phone screenshots are four screens of scroll.
pub fn gallery(tiles: impl IntoIterator<Item = El>) -> El {
    row()
        .my(12.0)
        .w_full()
        .flex_wrap()
        .items_start()
        .gap(GAP)
        .children(tiles)
}

/// One picture of a [`gallery`], opening its message's viewer. `missing` is
/// drawn in its place where there turns out to be no picture.
pub fn gallery_picture(
    app: &App,
    id: &str,
    root: Option<&Root>,
    picture: &Picture,
    set: &MediaSet,
    missing: impl FnOnce() -> Option<El>,
) -> El {
    // 288 rather than 320, since four phone screenshots then fit one row of a
    // bot's bubble.
    let frame = Frame {
        shape: Shape::Whole {
            max_w: 576.0,
            max_h: 288.0,
        },
        border: 1.0,
        corner: radius::LG,
        dims: true,
    };
    in_message(app, id, root, picture, set, &frame, missing)
}

/// A picture file an agent named in its reply, drawn where it is named. In a
/// message `set` is that message's; alone, it is a fresh one.
pub fn proof_image(
    app: &App,
    id: &str,
    root: Option<&Root>,
    picture: &Picture,
    set: &MediaSet,
    missing: impl FnOnce() -> Option<El>,
) -> El {
    let frame = Frame {
        shape: Shape::Whole {
            max_w: f32::INFINITY,
            // The border is the button's, outside the picture's own cap.
            max_h: 288.0 + 2.0,
        },
        border: 1.0,
        corner: radius::XL,
        dims: false,
    };
    let e = in_message(app, id, root, picture, set, &frame, missing);
    let known = shown(app, &picture.key).size.is_some();
    // The gap above is the picture's: words in its place sit where words do.
    if known && !copy_failed(app, &copy_id(id, &picture.key)) {
        e.mt(6.0)
    } else {
        e
    }
}

fn in_message(
    app: &App,
    id: &str,
    root: Option<&Root>,
    picture: &Picture,
    set: &MediaSet,
    frame: &Frame,
    missing: impl FnOnce() -> Option<El>,
) -> El {
    let place = set.add(id, Media::Picture(picture.clone()));
    let drawn = picture_box(app, id, root, picture, frame, true);
    let (key, joined, set) = (opener(id), set.clone(), set.clone());
    // On the outside, which stays as the picture inside it comes and goes.
    let arrives = move |app: &mut App, tx: &mut Tx| {
        if !joined.joined(app) {
            tx.live_only();
        }
    };
    if copy_failed(app, &copy_id(id, &picture.key)) {
        // Still watched, out of the way, or it would be asked for again.
        let place = row().key(key).on_mount(arrives).child(drawn.absolute(0.0, 0.0));
        return match missing() {
            Some(words) => place.w_fit().max_w_full().child(words),
            None => place.absolute(0.0, 0.0).size(0.0, 0.0),
        };
    }
    let button = holder(app, picture, frame).child(drawn);
    pressed(button, &key.clone(), move |app| set.open(app, place, &key))
        .cursor(Cursor::ZoomIn)
        .on_mount(arrives)
        .label(picture.label())
}

/// `item` at `side` points square, cropped to fill it: a picture, or a
/// recording's first frame under a play mark. A pulsing box stands in until it
/// comes; a broken one stops pulsing and shows nothing.
pub fn thumb(app: &App, id: &str, root: Option<&Root>, item: &Media, side: f32) -> El {
    let look = app.look();
    let Media::Picture(picture) = item else {
        let (frame, done) = still(app, id, item, side, true);
        return el()
            .size(side, side)
            .children((!done).then(|| pulse(look, side)))
            .child(frame.absolute(0.0, 0.0))
            .child(play_mark(side));
    };
    let e = covered(app, id, root, picture, el().size(side, side), Room::Square(side));
    let waiting = shown(app, &picture.key).image.is_none() && !copy_failed(app, &copy_id(id, &picture.key));
    e.children(waiting.then(|| pulse(look, side)))
}

/// `picture` cropped to fill `frame`, which brings its own size. The frame is
/// left as it is until the picture comes, and where it never does.
pub fn cover(app: &App, id: &str, root: Option<&Root>, picture: &Picture, frame: El) -> El {
    covered(app, id, root, picture, frame, Room::Whole)
}

fn covered(app: &App, id: &str, root: Option<&Root>, picture: &Picture, frame: El, room: Room) -> El {
    let drawing = Drawing {
        room,
        probe: false,
        asks: false,
        border: 0.0,
    };
    let e = watched(frame, id, root, picture, drawing);
    match shown(app, &picture.key).layers() {
        // `frame` rounds what it holds itself, where it is rounded.
        Some(layers) => layers.on(e, Some(SurfaceFit::Fill), 0.0),
        None => e,
    }
}

/// The mark over a recording's still, which is otherwise a screenshot of the
/// same page. 24px in a tile, 16 in a list row.
fn play_mark(side: f32) -> El {
    let (disc, glyph) = if side <= 24.0 { (16.0, 8.0) } else { (24.0, 12.0) };
    let white = rune::Color::WHITE;
    let mark = icon(&PLAY, glyph).color(white).offset(1.0, 0.0);
    let disc = row()
        .size(disc, disc)
        .center()
        .radius(disc / 2.0)
        .fill(fade(rune::Color::BLACK, 0.55))
        .backdrop_blur(8.0)
        .child(mark);
    row().absolute(0.0, 0.0).size(side, side).center().child(disc)
}

/// Tailwind's `animate-pulse`.
fn pulse(look: &Theme, side: f32) -> El {
    static BEATS: [Beat; 3] = [
        Beat::new(0.0),
        Beat::new(1.0).opacity(0.5).easing(EASE),
        Beat::new(2.0).easing(EASE),
    ];
    const EASE: Easing = Easing::cubic(0.4, 0.0, 0.6, 1.0);
    el().key("pulse")
        .absolute(0.0, 0.0)
        .size(side, side)
        .fill(look.c.muted)
        .sequence(Sequence::new(&BEATS).repeating())
        .motion_intent(MotionIntent::PULSE)
        .a11y_hidden()
}

fn count_tile(look: &Theme, hidden: usize) -> El {
    let words = text(format!("+{hidden}"))
        .font(type_::CHAT)
        .color(look.c.muted_foreground)
        .group_color(look.c.foreground);
    row()
        .size(TILE, TILE)
        .center()
        .radius(radius::MD)
        .fill(look.c.card)
        .hover_fill(look.c.muted)
        .child(words)
}

/// How wide a picture is drawn, border and all, where its column has the room.
fn width(size: Size, border: f32, max_w: f32, max_h: f32) -> f32 {
    let edge = border * 2.0;
    let ratio = size.w as f32 / size.h as f32;
    ((size.w as f32).min((max_h - edge) * ratio) + edge).min(max_w)
}

/// What a picture is put in. It takes the width, so that in a narrower column
/// the picture inside, as wide as it, keeps its shape.
fn holder(app: &App, picture: &Picture, frame: &Frame) -> El {
    // Beside a taller one it is stretched, with its picture in its middle.
    let e = row().items_center().min_w(0.0);
    match (frame.shape, shown(app, &picture.key).size) {
        (Shape::Whole { max_w, max_h }, Some(size)) => e.w_full().max_w(width(size, frame.border, max_w, max_h)),
        _ => e.w_fit().max_w_full(),
    }
}

/// The picture itself, or a placeholder of its size, for its [`holder`]. One of
/// no known size takes no room, but is still watched: coming near is what reads it.
fn picture_box(app: &App, id: &str, root: Option<&Root>, picture: &Picture, frame: &Frame, probe: bool) -> El {
    let look = app.look();
    let drawn = shown(app, &picture.key);
    let size = drawn.size;
    let failed = copy_failed(app, &copy_id(id, &picture.key));
    let drawing = Drawing {
        room: frame.shape.room(frame.border),
        border: frame.border,
        probe,
        asks: false,
    };
    let e = watched(el(), id, root, picture, drawing);
    let e = match (frame.shape, size) {
        (Shape::Tile { side }, _) => e.size(side, side),
        (Shape::Whole { max_w, max_h }, Some(size)) if !failed => {
            let w = width(size, frame.border, max_w, max_h);
            let edge = frame.border * 2.0;
            let h = (w - edge) * size.h as f32 / size.w as f32 + edge;
            e.w_full().aspect_ratio(w / h)
        }
        (Shape::Whole { .. }, _) => return e,
    };
    let corner = (frame.corner - frame.border).max(0.0);
    let inside = el().w_full().h_full().radius(corner);
    let e = match drawn.layers() {
        Some(layers) => e.child(layers.on(inside, Some(SurfaceFit::Fill), corner)),
        None if failed => e,
        None => e.fill(look.c.muted),
    };
    let e = e
        .padding(frame.border)
        .radius(frame.corner)
        .border(frame.border, look.c.border);
    if frame.dims { e.group_opacity(1.0, 0.9) } else { e }
}

/// Keeps `picture` read for as long as this empty element is on the page, for a
/// caller that draws it another way, from [`shown`]. `id` as for a row.
pub fn watch(id: &str, root: Option<&Root>, picture: &Picture) -> El {
    let drawing = Drawing {
        room: Room::Whole,
        probe: true,
        asks: false,
        border: 0.0,
    };
    watched(el(), id, root, picture, drawing)
}

/// Asks for `picture` for as long as this empty element is on the page, till its
/// size is known. From then on what draws it, in `room`, has it read ([`placed`]).
pub fn ask(id: &str, picture: &Picture, room: Room) -> El {
    let (probe, asks, border) = (true, true, 0.0);
    // Not `id`, which a [`watch`] of the same picture may go by.
    watched(
        el(),
        &format!("{id}/ask"),
        None,
        picture,
        Drawing {
            room,
            probe,
            asks,
            border,
        },
    )
}

/// Has `e`, which draws `picture` in `room`, keep it read while it is in the
/// window or near it.
pub fn placed(e: El, id: &str, picture: &Picture, room: Room) -> El {
    let drawing = Drawing {
        room,
        probe: false,
        asks: false,
        border: 0.0,
    };
    // Around it, since `e` has a key and a layout of its own.
    let inside = el().absolute(0.0, 0.0).w_full().h_full();
    e.child(watched(inside, id, Some(&Root::window()), picture, drawing))
}

/// Has `e`, copy `id` of `picture`, say when it comes, goes and moves.
fn watched(e: El, id: &str, root: Option<&Root>, picture: &Picture, drawing: Drawing) -> El {
    let id = copy_id(id, &picture.key);
    let (held, scroller, gone, moved) = (picture.clone(), root.cloned(), id.clone(), id.clone());
    let e = e
        .key(id.clone())
        .transition(Transition::none())
        .on_mount(move |app: &mut App, tx: &mut Tx| {
            let view = if scroller.is_some() {
                View::Unreported
            } else {
                View::Visible
            };
            quietly(app, tx, |app| {
                load::mount_in(app, &held, &id, scroller.as_ref(), view, drawing);
            });
        })
        .on_unmount(move |app: &mut App, tx: &mut Tx| quietly(app, tx, |app| load::unmount(app, &gone)));
    if root.is_none() {
        return e;
    }
    let in_window = root == Some(&Root::window());
    e.on_layout_tx(move |app: &mut App, rect, tx: &mut Tx| {
        let resized = in_window && near::frame(app);
        if !load::laid_out(app, &moved, rect) && !resized {
            tx.live_only();
        }
    })
}

/// Runs `f`, and draws again only where it changed a picture: rows come and go
/// all the while a chat scrolls.
fn quietly(app: &mut App, tx: &mut Tx, f: impl FnOnce(&mut App)) {
    let before = load::version(app);
    f(app);
    if load::version(app) == before {
        tx.live_only();
    }
}

/// The key of the button round copy `id`, which gets the focus back.
fn opener(id: &str) -> String {
    format!("open/{id}")
}

/// Makes `e` the button that opens the viewer on `items[at]`.
fn opens(e: El, id: &str, items: &[Media], at: usize) -> El {
    let (items, key) = (items.to_vec(), opener(id));
    pressed(e, &key.clone(), move |app| Viewer::open(app, items.clone(), at, &key))
}

fn pressed(e: El, key: &str, press: impl Fn(&mut App) + 'static) -> El {
    e.key(key)
        .role("button")
        .hover_group_pointer()
        .cursor(Cursor::Default)
        .on_press(move |app: &mut App, _: &mut Tx| press(app))
}

#[cfg(test)]
#[path = "tests/rows.rs"]
mod tests;
