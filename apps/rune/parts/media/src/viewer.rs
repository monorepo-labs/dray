//! A message's pictures and recordings at full size, over the whole window
//! (`ImageLightbox.tsx`).

use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;
use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{
    Color, Current, Curve, Easing, El, Icon, Key, KeyEvent, Shadow, Spring, SpringPair, SurfaceFit, Transition, Tx,
    col, el, icon, row, text,
};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Layer, Size, Variant, focus_ring, headless, kbd};
use ui_base::{Action, App, Shown, radius, type_};
use ui_pictures::{Media, viewed_around};

use crate::{Spot, State, button, clips, player, pulse, solid, state, thumb};

const PAD: f32 = 40.0;
pub const THUMB: f32 = 48.0;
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
    items: Vec<Shown>,
    /// The same, as `ui_pictures` knows them.
    media: Vec<Media>,
    /// Which of the strip's thumbs came near, and so are drawn.
    near: HashSet<usize>,
    at: usize,
    spot: Spot,
    by: By,
}

/// Who put the viewer up, and so who hears of it.
#[derive(Clone, Copy, PartialEq)]
pub enum By {
    /// A message. Focus goes back to what was pressed.
    Message,
    /// A composer's tray, whose editor takes the caret again.
    Tray,
    /// Whoever draws [`ui_base::Place::Viewer`], and keeps the item shown.
    Place,
}

impl Viewer {
    #[cfg(test)]
    pub fn at(&self) -> usize {
        self.at
    }
}

/// Puts `items` up. Where they are up already the set changes round the item
/// shown, which a picture that loads late must not move.
pub fn open(app: &mut App, items: Vec<Shown>, at: usize, by: By, tx: &mut Tx) {
    let shown = up(app).map(|v| v.items[v.at].clone());
    let kept = shown.and_then(|shown| items.iter().position(|i| *i == shown));
    if kept.is_none() {
        put_down(app);
    }
    if items.is_empty() {
        return;
    }
    let at = kept.unwrap_or(at).min(items.len() - 1);
    app.part_mut::<State>().viewer = Some(Viewer {
        media: items.iter().map(Media::from).collect(),
        near: HashSet::new(),
        spot: Spot::now(app),
        items,
        at,
        by,
    });
    show(app, at, tx);
}

/// The viewer, in the chat it was opened in.
fn up(app: &App) -> Option<&Viewer> {
    state(app).viewer.as_ref().filter(|v| v.spot.still(app))
}

/// Whether `item` was tried and cannot be shown.
pub fn broken(app: &App, item: &Shown) -> bool {
    match Media::from(item).picture() {
        Some(picture) => ui_pictures::shown(app, &picture.key).failed,
        None => state(app).clips.broken(&item.src),
    }
}

fn close(app: &mut App, tx: &mut Tx) {
    match put_down(app) {
        Some(By::Tray) => app.act(Action::FocusComposer, tx),
        Some(By::Place) => app.act(Action::Viewer(None), tx),
        Some(By::Message) | None => {}
    }
}

fn put_down(app: &mut App) -> Option<By> {
    let state = app.part_mut::<State>();
    let viewer = state.viewer.take()?;
    state.clips.drop_clip(&clip_key(&viewer.items[viewer.at]));
    for item in &viewer.items {
        state.clips.drop_clip(&thumb::clip_key("strip", &item.src));
    }
    ui_pictures::keep(app, "media", &[], None);
    Some(viewer.by)
}

/// The viewer where someone else keeps its set and its place. It is laid over
/// the window from here, so what this returns takes no room.
pub fn hosted(items: &[Shown], at: usize) -> El {
    let mut set = DefaultHasher::new();
    for item in items {
        (&item.src, item.video).hash(&mut set);
    }
    let items = items.to_vec();
    // A set that grows mounts a new child, and the viewer stays on its item.
    let ask = el()
        .key(format!("set/{:x}", set.finish()))
        .on_mount(move |app: &mut App, tx: &mut Tx| open(app, items.clone(), at, By::Place, tx));
    el().key("viewer/host")
        .absolute(0.0, 0.0)
        .on_unmount(|app: &mut App, _: &mut Tx| {
            if state(app).viewer.as_ref().is_some_and(|v| v.by == By::Place) {
                put_down(app);
            }
        })
        .child(ask)
}

/// Moves to item `at`, clamped: the caller counts from a row of thumbnails.
fn show(app: &mut App, at: usize, tx: &mut Tx) {
    let state = app.part_mut::<State>();
    let Some(viewer) = &mut state.viewer else { return };
    let at = at.min(viewer.items.len() - 1);
    // Stepping away stops a recording rather than carrying its place to the next.
    let (from, to) = (&viewer.items[viewer.at], &viewer.items[at]);
    if from.src != to.src {
        state.clips.drop_clip(&clip_key(from));
    }
    viewer.at = at;
    let items = viewer.items.clone();
    let around = viewed_around(items.len(), at);
    let around: Vec<_> = around
        .into_iter()
        .filter_map(|i| viewer.media[i].picture())
        .cloned()
        .collect();
    let on = viewer.media[at].picture().map(|p| p.key.clone());
    ui_pictures::keep(app, "media", &around, on.as_deref());
    // Here as well as on mount: one left and come back to within a frame never mounts.
    if items[at].video {
        clips::mount(app, &clip_key(&items[at]), &items[at].src);
    }
    for i in near(items.len(), at) {
        want(app, i);
    }
    centre(app, tx);
}

/// The reader's own move to item `at`.
fn pick(app: &mut App, at: usize, tx: &mut Tx) {
    show(app, at, tx);
    if let Some(v) = &state(app).viewer
        && v.by == By::Place
    {
        app.act(Action::Viewer(Some(v.items[v.at].src.clone())), tx);
    }
}

/// Loads thumb `i` of the strip, unless it is here.
fn want(app: &mut App, i: usize) {
    let state = app.part_mut::<State>();
    let Some(viewer) = &mut state.viewer else { return };
    viewer.near.insert(i);
    let item = &viewer.items[i];
    let (key, src) = (thumb::clip_key("strip", &item.src), item.src.clone());
    if item.video && !state.clips.holds(&key) {
        clips::mount_thumb(app, &key, &src, THUMB);
    }
}

/// Scrolls the strip so the item shown is in its middle.
fn centre(app: &mut App, tx: &mut Tx) {
    if let Some(viewer) = &state(app).viewer {
        tx.scroll_to_x(SCROLLER, viewer.at as f32 * STRIDE);
    }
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
            pick(app, step(v.items.len(), v.at, on), tx);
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

fn clip_key(item: &Shown) -> String {
    format!("viewer/{}", item.src)
}

pub fn draw(app: &App, layer: &mut Layer) {
    let Some(viewer) = up(app) else { return };
    let Viewer { items, media, at, .. } = viewer;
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
        // Gone with its chat, rather than waiting for the reader to come back to it.
        .on_unmount(|app: &mut App, tx: &mut Tx| {
            if up(app).is_none() {
                close(app, tx);
            }
        })
        .child(
            shut(el())
                .key("room")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .child(shown(app, item, &media[*at], area, (width, height))),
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
            .child(foot_of(app, viewer, area.0));
    }
    let page = page.child(
        solid(row())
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
fn shown(app: &App, item: &Shown, media: &Media, area: (f32, f32), window: (f32, f32)) -> El {
    let Some(picture) = media.picture() else {
        let room = (window.0 * 0.8, window.1 * 0.75);
        let key = clip_key(item);
        if let Some(why) = state(app).clips.refusal(&key) {
            // Mounted still, as one written late is asked for again.
            let line = solid(text(why)).key("why").font(type_::UI).color(Color::WHITE);
            return col()
                .items_center()
                .child(line)
                .child(player::viewed(app, &key, item, room));
        }
        return col()
            .items_center()
            .max_w_full()
            .child(player::viewed(app, &key, item, room));
    };
    let drawn = ui_pictures::shown(app, &picture.key);
    match drawn.layers().zip(drawn.size) {
        None if !drawn.failed => {
            let side = window.0.min(window.1) * 0.6;
            solid(pulse())
                .size(side, side)
                .max_h(area.1)
                .radius(radius::LG)
                .fill(Color::WHITE.alpha(0.1))
        }
        // What an `<img>` that cannot load says in its place.
        None => solid(text(item.name.clone()))
            .font(rune::TextStyle {
                size: 16.0,
                ..type_::CHAT
            })
            .color(app.look().c.foreground)
            .transition(Transition::none()),
        Some((layers, size)) => {
            let (w, h) = player::fit((size.w as f32, size.h as f32), (area.0 * 0.8, area.1 * 0.8));
            let whole = solid(el())
                .size(w, h)
                .key(format!("whole/{}", item.src))
                .role("img")
                .label(item.name.clone())
                .radius(radius::LG)
                .transition(Transition::none());
            layers.on(whole, Some(SurfaceFit::Fit), radius::LG)
        }
    }
}

/// One of the strip's thumbs, a pulsing box standing in until it comes.
fn still(app: &App, viewer: &Viewer, i: usize) -> El {
    let (item, media) = (&viewer.items[i], &viewer.media[i]);
    if item.video {
        return thumb::film(app, "strip", item, radius::MD);
    }
    let made = viewer
        .near
        .contains(&i)
        .then(|| ui_pictures::small_thumb(app, &format!("strip/{i}"), media, THUMB));
    let waits = made.as_ref().is_none_or(|(_, done)| !done);
    el().children(made.map(|(still, _)| still.radius(radius::MD)))
        .children(waits.then(|| thumb::waiting(app, radius::MD).absolute(0.0, 0.0)))
}

/// The strip of thumbnails, and the line under it.
fn foot_of(app: &App, viewer: &Viewer, room: f32) -> El {
    let (look, items, at) = (app.look(), &viewer.items, viewer.at);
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
                .hover_group_pointer()
                .on_visible(move |app: &mut App, on, _: &mut Tx| {
                    if on {
                        want(app, i);
                    }
                })
                .child(
                    el().w_full()
                        .h_full()
                        .group_opacity(rest, over)
                        .group_motion(fade, fade)
                        .child(still(app, viewer, i)),
                )
                .on_press(move |app: &mut App, tx: &mut Tx| pick(app, i, tx));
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
    solid(col())
        .key("foot")
        .items_center()
        .gap(8.0)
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
}
