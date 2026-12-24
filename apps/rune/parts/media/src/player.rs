//! A recording with Dray's own controls (`VideoPlayer.tsx`), and the same one
//! filling the screen.

use std::time::{Duration, Instant};

use rune::{Color, Cursor, Curve, Easing, El, Player, SurfaceFit, Transition, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Layer, focus_ring, headless};
use ui_base::{Action, App, MediaItem, radius, type_};

use crate::clips::{self, Clip};
use crate::thumb::{PAUSE, PLAY, backing};
use crate::{State, button, state};

/// `max-h-96`.
const TALLEST: f32 = 384.0;
/// What a browser gives a video whose size it does not know yet.
const UNKNOWN: (f32, f32) = (300.0, 150.0);
/// How long the controls stay over a recording that plays full screen.
const RESTS: Duration = Duration::from_secs(3);

/// The recording filling the screen.
pub struct Full {
    key: String,
    /// The window filled the screen before, so it stays that way after.
    was: bool,
    moved: Instant,
}

/// What the corner button does.
#[derive(Clone)]
enum Expand {
    /// A recording on its own fills the screen.
    Screen,
    /// One beside others opens the message's viewer on itself, to be looked at with them.
    Viewer(Vec<MediaItem>, usize),
    Leave,
}

/// The player where a message names `items[at]`. Nothing at all for a path that
/// holds no video.
pub fn inline(app: &App, id: &str, items: &[MediaItem], at: usize) -> El {
    let Some(item) = items.get(at) else { return el() };
    let expand = match items.len() {
        0 | 1 => Expand::Screen,
        _ => Expand::Viewer(items.to_vec(), at),
    };
    let key = format!("player/{id}/{}", item.src);
    let (width, height) = (f32::INFINITY, TALLEST);
    mounted(&key, &item.src, boxed(app, &key, &item.name, (width, height), expand))
}

/// The player in the viewer, within `room`.
pub fn viewed(app: &App, key: &str, item: &MediaItem, room: (f32, f32)) -> El {
    mounted(key, &item.src, boxed(app, key, &item.name, room, Expand::Screen))
}

fn mounted(key: &str, src: &str, player: Option<El>) -> El {
    let (mount, src, gone) = (key.to_string(), src.to_string(), key.to_string());
    col()
        .key(key)
        .w_full()
        .children(player)
        .on_mount(move |app: &mut App, _: &mut Tx| clips::mount(app, &mount, &src))
        .on_unmount(move |app: &mut App, _: &mut Tx| app.part_mut::<State>().clips.hide(&gone))
}

/// The most of `of` that fits in `room`, never larger than itself.
pub fn fit(of: (f32, f32), room: (f32, f32)) -> (f32, f32) {
    let k = (room.0 / of.0).min(room.1 / of.1).clamp(0.0, 1.0);
    (of.0 * k, of.1 * k)
}

fn boxed(app: &App, key: &str, name: &str, room: (f32, f32), expand: Expand) -> Option<El> {
    let player = app.part::<State>()?.clips.player(key)?;
    let natural = player.natural_size().map_or(UNKNOWN, |(w, h)| (w as f32, h as f32));
    let (w, h) = fit(natural, room);
    let picture = el()
        .w_full()
        .aspect_ratio(w / h)
        .radius(radius::XL - 1.0)
        .cursor(Cursor::Pointer)
        .video(player, SurfaceFit::Fit)
        .on_background_press(toggle(key));
    let playing = player.is_playing();
    let play = (!playing).then(|| {
        button(focus_ring(app.look(), backing(el())))
            .key("play")
            .label("Play")
            .size(48.0, 48.0)
            .radius(24.0)
            .center()
            .cursor(Cursor::Pointer)
            .child(icon(&PLAY, 20.0).color(Color::WHITE).offset(1.0, 0.0))
            .on_press(toggle(key))
    });
    Some(
        col()
            .key("video")
            .label(name)
            .hover_group()
            .mt(6.0)
            // The border lies outside the picture, as CSS adds it.
            .w(w + 2.0)
            .max_w_full()
            .padding(1.0)
            .radius(radius::XL)
            .border(1.0, app.look().c.border)
            .transition(Transition::none())
            .child(picture)
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .center()
                    .children(play.map(|e| e.transition(Transition::none()))),
            )
            .child(bar(app, key, !playing, expand).pin(Some(9.0), None, Some(9.0), Some(9.0))),
    )
}

fn toggle(key: &str) -> impl Fn(&mut App, &mut Tx) + 'static {
    let key = key.to_string();
    move |app, _| clips::toggle(app, &key)
}

/// The controls along the bottom. `held` keeps them up; otherwise they show
/// while the pointer is over the recording.
fn bar(app: &App, key: &str, held: bool, expand: Expand) -> El {
    let (look, clips) = (app.look(), &state(app).clips);
    let playing = clips.player(key).is_some_and(Player::is_playing);
    let (time, duration) = clips.times(key);
    let glyph = |name: &str, i| {
        button(focus_ring(look, el()))
            .key(name)
            .label(name)
            .cursor(Cursor::Pointer)
            .child(icon(i, 16.0).color(Color::WHITE))
    };
    let (word, sign) = if playing { ("Pause", &PAUSE) } else { ("Play", &PLAY) };
    let stamp = rune::TextStyle {
        features: "'tnum' 1",
        ..type_::XS
    };
    let of = key.to_string();
    let corner = match expand {
        Expand::Leave => "Exit full screen",
        _ => "Full screen",
    };
    let fade = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));
    let rest = if held { 1.0 } else { 0.0 };
    backing(row())
        .key("bar")
        .items_center()
        .gap(8.0)
        .px(8.0)
        .py(4.0)
        .radius(radius::LG)
        .group_opacity(rest, 1.0)
        .group_motion(fade, fade)
        // A press on it is not one on the picture under it.
        .on_background_press(|_: &mut App| {})
        .child(glyph(word, sign).on_press(toggle(key)))
        .child(seek(key, time, duration))
        .child(
            text(format!("{} / {}", clock(time), clock(duration)))
                .font(stamp)
                .color(Color::WHITE),
        )
        .child(
            glyph(corner, &lucide::MAXIMIZE).on_press(move |app: &mut App, tx: &mut Tx| press(app, tx, &of, &expand)),
        )
}

/// Chromium's and WebKitGTK's own range input, 4px tall under `accent-white`.
fn seek(key: &str, time: f64, duration: f64) -> El {
    const KNOB: f32 = 16.0;
    let at = if duration > 0.0 {
        (time / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let track = |fill: Color| el().h(4.0).radius(2.0).fill(fill);
    // The knob's centre runs from half a knob in to half a knob short.
    let line = row()
        .items_center()
        .instant_changes()
        .w_full()
        .child(track(Color::WHITE).grow(at.max(0.0001)))
        .child(el().size(KNOB, KNOB).radius(KNOB / 2.0).fill(Color::WHITE))
        .child(
            track(Color::srgb(0x3b3b3b))
                .border(1.0, Color::srgb(0x858585))
                .grow((1.0 - at).max(0.0001)),
        );
    let (moved, of) = (key.to_string(), key.to_string());
    headless::slider::Slider::new_f64("seek", time.min(duration))
        .range_f64(0.0..=duration.max(0.01))
        .step_f64(0.01)
        .knob_size(KNOB)
        .label("Seek")
        .content(
            el().h(KNOB)
                .grow(1.0)
                .min_w(0.0)
                .items_center()
                .cursor(Cursor::Pointer)
                .child(line),
        )
        .on_change_f64(move |app: &mut App, to, _| clips::seek(app, &moved, to))
        .build()
        .on_focus_change(move |app: &mut App, on, _: &mut Tx| {
            let clips = &mut app.part_mut::<State>().clips;
            clips.seeking = on.then(|| of.clone());
        })
}

fn press(app: &mut App, tx: &mut Tx, key: &str, expand: &Expand) {
    match expand {
        Expand::Screen => {
            let was = app.window.get().full_screen;
            tx.set_full_screen(true);
            app.part_mut::<State>().full = Some(Full {
                key: key.into(),
                was,
                moved: Instant::now(),
            });
        }
        Expand::Viewer(items, at) => {
            if let Some(player) = app.part_mut::<State>().clips.player(key) {
                player.pause();
            }
            app.act(
                Action::ViewMedia {
                    items: items.clone(),
                    at: *at,
                },
                tx,
            );
        }
        Expand::Leave => leave(app, tx),
    }
}

fn leave(app: &mut App, tx: &mut Tx) {
    if let Some(full) = app.part_mut::<State>().full.take()
        && !full.was
    {
        tx.set_full_screen(false);
    }
}

/// The recording over the whole screen. A browser draws its own controls there;
/// these are Dray's, gone once the pointer rests.
pub fn full(app: &App, layer: &mut Layer) {
    let Some(full) = &state(app).full else { return };
    let Some(player) = state(app).clips.player(&full.key) else {
        return;
    };
    let held = !player.is_playing() || full.moved.elapsed() < RESTS;
    let stage = el()
        .w_full()
        .h_full()
        .fill(Color::BLACK)
        .transition(Transition::none())
        .child(
            el().w_full()
                .h_full()
                .video(player, SurfaceFit::Fit)
                .on_background_press(toggle(&full.key)),
        )
        .children(held.then(|| {
            bar(app, &full.key, true, Expand::Leave)
                .pin(Some(16.0), None, Some(16.0), Some(16.0))
                .transition(Transition::opacity())
        }))
        // Leaving by the system's own button leaves this too.
        .children(
            app.window
                .get()
                .full_screen
                .then(|| el().key("on-screen").on_unmount(leave)),
        )
        .on_pointer_move_local(|app: &mut App, _, _: &mut Tx| {
            if let Some(full) = &mut app.part_mut::<State>().full {
                full.moved = Instant::now();
            }
        });
    headless::Dialog::new("media-full")
        .open(true)
        .label("Full screen")
        .click_outside(false)
        .scrim(el().transition(Transition::none()))
        .content(stage)
        .on_close_tx(leave)
        .build(layer);
}

/// Whether `clip` was looked for and is not a recording.
pub fn refused(app: &App, key: &str) -> bool {
    match state(app).clips.get(key) {
        Some(Clip::Refused) => true,
        Some(Clip::Ready(_)) => state(app).clips.player(key).is_none(),
        _ => false,
    }
}

fn clock(seconds: f64) -> String {
    let s = if seconds.is_finite() {
        seconds.max(0.0) as u64
    } else {
        0
    };
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_counts_whole_seconds() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(5.99), "0:05");
        assert_eq!(clock(90.0), "1:30");
        assert_eq!(clock(3661.0), "61:01");
        assert_eq!(clock(f64::NAN), "0:00");
        assert_eq!(clock(f64::INFINITY), "0:00");
    }

    #[test]
    fn a_picture_is_fitted_but_never_enlarged() {
        assert_eq!(fit((1280.0, 768.0), (f32::INFINITY, 384.0)), (640.0, 384.0));
        assert_eq!(fit((320.0, 180.0), (960.0, 600.0)), (320.0, 180.0));
        assert_eq!(fit((3000.0, 100.0), (960.0, 600.0)), (960.0, 32.0));
    }
}
