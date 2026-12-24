//! A message's pictures and recordings at full size, over the whole window
//! (`ImageLightbox.tsx`).

use std::f32::consts::FRAC_PI_2;

use rune::{
    Color, Current, Cursor, Curve, Easing, El, Icon, Key, KeyEvent, Shadow, Spring, SpringPair, SurfaceFit, Transition,
    Tx, col, el, icon, row, text,
};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Layer, Size, Variant, focus_ring, headless, kbd};
use ui_base::{App, MediaItem, radius, type_};

use crate::pictures::{self, Cut, Drawn};
use crate::{State, button, player, pulse, state, thumb};

const PAD: f32 = 40.0;
const THUMB: f32 = 48.0;
/// A thumb and the gap after it.
const STRIDE: f32 = THUMB + 8.0;
/// Thumbs in view at most. Past this the strip scrolls.
const IN_VIEW: usize = 10;
/// `35.5rem`: ten thumbs, their gaps and the strip's padding.
const STRIP: f32 = 568.0;
/// Thumbs loaded to each side of the one shown, a strip's width and some.
const NEAR: usize = 16;
/// The strip, the line under it and the gaps between: what the picture gives up.
const FOOT: f32 = 16.0 + 64.0 + 8.0 + 20.0;
const SCROLLER: &str = "viewer/strip";

pub struct Viewer {
    items: Vec<MediaItem>,
    at: usize,
}

impl Viewer {
    #[cfg(test)]
    pub fn at(&self) -> usize {
        self.at
    }
}

/// Puts `items` up, or changes them while they are up.
pub fn open(app: &mut App, items: Vec<MediaItem>, at: usize, tx: &mut Tx) {
    if items.is_empty() {
        return close(app, tx);
    }
    for i in near(items.len(), at) {
        thumb::want(app, "strip", &items[i]);
    }
    app.part_mut::<State>().viewer = Some(Viewer { items, at: 0 });
    show(app, at, tx);
}

fn close(app: &mut App, _: &mut Tx) {
    let state = app.part_mut::<State>();
    let Some(viewer) = state.viewer.take() else { return };
    state.clips.drop_clip(&clip_key(&viewer.items[viewer.at]));
    for item in &viewer.items {
        state.clips.drop_clip(&thumb::clip_key("strip", &item.src));
    }
    state.pictures.keep_whole(&[]);
}

/// Moves to item `at`, clamped: the caller counts from a row of thumbnails.
fn show(app: &mut App, at: usize, tx: &mut Tx) {
    let state = app.part_mut::<State>();
    let Some(viewer) = &mut state.viewer else { return };
    let at = at.min(viewer.items.len() - 1);
    // Stepping away stops a recording rather than carrying its place to the next.
    if at != viewer.at {
        state.clips.drop_clip(&clip_key(&viewer.items[viewer.at]));
    }
    viewer.at = at;
    let items = viewer.items.clone();
    let around: Vec<_> = around(items.len(), at)
        .into_iter()
        .filter(|i| !items[*i].video)
        .map(|i| items[i].src.as_str())
        .collect();
    state.pictures.keep_whole(&around);
    for src in around {
        pictures::want(app, Cut::Whole, src);
    }
    for i in near(items.len(), at) {
        if !items[i].video {
            pictures::want(app, Cut::Thumb, &items[i].src);
        } else if state_of(app, &items[i]).is_none() {
            thumb::want(app, "strip", &items[i]);
        }
    }
    centre(app, tx);
}

/// Scrolls the strip so the item shown is in its middle.
fn centre(app: &mut App, tx: &mut Tx) {
    if let Some(viewer) = &state(app).viewer {
        tx.scroll_to_x(SCROLLER, viewer.at as f32 * STRIDE);
    }
}

fn state_of<'a>(app: &'a App, item: &MediaItem) -> Option<&'a crate::clips::Clip> {
    state(app).clips.get(&thumb::clip_key("strip", &item.src))
}

/// The item shown and one step to each side, wrapping: what stays loaded whole.
fn around(count: usize, at: usize) -> Vec<usize> {
    let mut all = vec![at, step(count, at, true), step(count, at, false)];
    all.sort_unstable();
    all.dedup();
    all
}

fn near(count: usize, at: usize) -> std::ops::Range<usize> {
    at.saturating_sub(NEAR).min(count)..(at + NEAR + 1).min(count)
}

fn step(count: usize, at: usize, on: bool) -> usize {
    (at + if on { 1 } else { count - 1 }) % count
}

fn step_by(on: bool) -> impl Fn(&mut App, &mut Tx) + Clone + 'static {
    move |app, tx| {
        if let Some(v) = &state(app).viewer {
            show(app, step(v.items.len(), v.at, on), tx);
        }
    }
}

/// ← and →, while there is something to step to. The seek bar keeps its own.
pub fn key(key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
    let State {
        viewer: Some(viewer),
        clips,
        full: None,
        ..
    } = state(app)
    else {
        return false;
    };
    let on = match key.key {
        Key::Left => false,
        Key::Right => true,
        _ => return false,
    };
    if viewer.items.len() < 2 || clips.seeking.is_some() {
        return false;
    }
    step_by(on)(app, tx);
    true
}

fn clip_key(item: &MediaItem) -> String {
    format!("viewer/{}", item.src)
}

pub fn draw(app: &App, layer: &mut Layer) {
    let Some(Viewer { items, at }) = &state(app).viewer else {
        return;
    };
    let (item, look) = (&items[*at], app.look());
    let (width, height) = app.window.get().size;
    let many = items.len() > 1;
    let foot = if many { FOOT } else { 0.0 };
    let area = (width - PAD * 2.0, height - PAD * 2.0 - foot);
    let shut = |e: El| e.on_background_press(close);
    let around = |name: &str, i: &'static Icon, size| {
        button(
            Button::new(name)
                .name(name)
                .icon(i)
                .variant(Variant::Secondary)
                .size(size)
                .build(look),
        )
    };
    let side = height / 2.0 - 16.0;

    // One press target for the frame and one for the room the picture is centred
    // in: the space beside a tall screenshot is the obvious place to click to get out.
    let mut page = shut(col())
        .w_full()
        .h_full()
        .padding(PAD)
        .gap(16.0)
        .items_center()
        .transition(quick(Transition::scale(0.95)))
        .child(
            shut(el())
                .key("room")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .child(shown(app, item, area, (width, height))),
        );
    if many {
        page = page
            .child(
                around("Previous image", &lucide::CHEVRON_LEFT, Size::Icon)
                    .on_press(step_by(false))
                    .pin(Some(16.0), Some(side), None, None),
            )
            .child(
                around("Next image", &lucide::CHEVRON_RIGHT, Size::Icon)
                    .on_press(step_by(true))
                    .pin(None, Some(side), Some(16.0), None),
            )
            .child(foot_of(app, items, *at, area.0));
    }
    let page = page.child(
        row()
            .items_center()
            .gap(8.0)
            .child(kbd(look, "Esc"))
            .child(around("Close", &lucide::X, Size::IconSm).on_press(close))
            .pin(None, Some(16.0), Some(16.0), None),
    );
    headless::Dialog::new("viewer")
        .open(true)
        .label(item.name.clone())
        .click_outside(false)
        .scrim(
            el().fill(Color::BLACK.alpha(0.8))
                .transition(quick(Transition::opacity())),
        )
        .content(page)
        .on_close_tx(close)
        .build(layer);
}

/// `animate-in`: 150ms each way.
fn quick(t: Transition) -> Transition {
    t.springs(SpringPair::new(Spring::new(0.15, 0.0), Spring::new(0.15, 0.0)))
}

/// The item itself, whole.
fn shown(app: &App, item: &MediaItem, area: (f32, f32), window: (f32, f32)) -> El {
    if item.video {
        let room = (window.0 * 0.8, window.1 * 0.75);
        let key = clip_key(item);
        // Nothing, as in a message, where the file holds no video.
        if player::refused(app, &key) {
            return el();
        }
        return col()
            .items_center()
            .max_w_full()
            .child(player::viewed(app, &key, item, room));
    }
    match state(app).pictures.get(Cut::Whole, &item.src) {
        Drawn::Pending => {
            let side = window.0.min(window.1) * 0.6;
            pulse()
                .size(side, side)
                .max_h(area.1)
                .radius(radius::LG)
                .fill(Color::WHITE.alpha(0.1))
        }
        // What an `<img>` that cannot load says in its place.
        Drawn::Failed => text(item.name.clone())
            .font(rune::TextStyle {
                size: 16.0,
                ..type_::CHAT
            })
            .color(app.look().c.foreground)
            .transition(Transition::none()),
        Drawn::Ready(image) => {
            let [w, h] = image.intrinsic_size().unwrap_or([1.0; 2]);
            let (w, h) = player::fit((w, h), (area.0 * 0.8, area.1 * 0.8));
            el().size(w, h)
                .key(format!("whole/{}", item.src))
                .role("img")
                .label(item.name.clone())
                .radius(radius::LG)
                .pixels_fit(image.pixels(), SurfaceFit::Fit)
                .transition(Transition::none())
                // Taken here, so a press on the picture does not close the viewer.
                .on_background_press(|_: &mut App| {})
        }
    }
}

/// The strip of thumbnails, and the line under it.
fn foot_of(app: &App, items: &[MediaItem], at: usize, room: f32) -> El {
    let look = app.look();
    let thumbs = row()
        .gap(STRIDE - THUMB)
        .items_center()
        .children(items.iter().enumerate().map(|(i, item)| {
            let here = i == at;
            let fade = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));
            let kind = if item.video { "video" } else { "image" };
            let (rest, over) = if here { (1.0, 1.0) } else { (0.5, 0.8) };
            let mut thumb = button(el())
                .key(format!("thumb/{i}"))
                .label(format!("Show {kind} {}", i + 1))
                .size(THUMB, THUMB)
                .radius(radius::MD)
                .cursor(Cursor::Pointer)
                .hover_group()
                .child(
                    el().w_full()
                        .h_full()
                        .group_opacity(rest, over)
                        .group_motion(fade, fade)
                        .child(thumb::thumb(app, "strip", item, radius::MD)),
                )
                .on_press(move |app: &mut App, tx: &mut Tx| show(app, i, tx));
            if here {
                thumb = thumb.current(Current::True).box_shadow(Shadow {
                    x: 0.0,
                    y: 0.0,
                    blur: 0.0,
                    spread: 2.0,
                    color: Color::WHITE,
                    inset: false,
                });
            }
            focus_ring(look, thumb)
        }));
    // 2px round the thumbs, or the current one's ring is cut off.
    let strip = if items.len() > IN_VIEW {
        let inner = room.min(STRIP) - 12.0;
        let edge = 40.0 / inner;
        // Half the strip less half a thumb, so the first and the last can reach
        // the centre too, and the fade only lands on empty space beside them.
        let side = inner / 2.0 - THUMB / 2.0;
        row()
            .key(SCROLLER)
            .w(inner)
            .scroll_x()
            .py(2.0)
            .px(side)
            .child(thumbs)
            .mask_linear(FRAC_PI_2, [(0.0, 0.0), (edge, 1.0), (1.0 - edge, 1.0), (1.0, 0.0)])
            .on_mount(centre)
    } else {
        row().padding(2.0).child(thumbs)
    };
    let arrow = |i: &'static Icon| {
        row()
            .size(20.0, 20.0)
            .center()
            .radius(radius::SM)
            .fill(look.c.muted)
            .child(icon(i, 12.0).color(look.c.muted_foreground))
    };
    let word = |s: &'static str| text(s).font(type_::UI).color(look.c.muted_foreground);
    col()
        .key("foot")
        .items_center()
        .gap(8.0)
        .on_background_press(|_: &mut App| {})
        .child(
            row()
                .padding(6.0)
                .radius(radius::XL)
                .fill(Color::BLACK.alpha(0.4))
                .child(strip),
        )
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(word("Arrow keys"))
                .child(
                    row()
                        .gap(4.0)
                        .child(arrow(&lucide::ARROW_LEFT))
                        .child(arrow(&lucide::ARROW_RIGHT)),
                )
                .child(word("to switch")),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepping_wraps_at_both_ends() {
        assert_eq!(step(3, 2, true), 0);
        assert_eq!(step(3, 0, false), 2);
        assert_eq!(step(3, 1, true), 2);
        assert_eq!(step(1, 0, true), 0);
    }

    #[test]
    fn the_ones_a_step_away_stay_loaded() {
        assert_eq!(around(12, 0), [0, 1, 11]);
        assert_eq!(around(12, 6), [5, 6, 7]);
        assert_eq!(around(2, 1), [0, 1]);
        assert_eq!(around(1, 0), [0]);
    }
}
