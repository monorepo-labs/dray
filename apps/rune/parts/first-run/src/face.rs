//! A carousel of faces, the picked one big in the middle (`FaceStep`).

use std::collections::BTreeMap;

use rune::{Easing, El, Key, Tx, el, text};
use ui_base::App;
use ui_base::faces::{Avatar, SHAPES};

use crate::flow::{self, Step};
use crate::page::{EASE_OUT, body, button, face, headline, hint, hints, line, step, white};
use crate::tween::{Timing, Tween};

const FACE: f32 = 200.0;
const WIDE: f32 = 1120.0;
/// The furthest place, where a face slides in from and out to, unseen.
const FAR: i64 = 4;

const SLIDE: Timing = Timing {
    lasts: 0.5,
    delay: 0.0,
    easing: Easing::cubic(0.32, 0.72, 0.0, 1.0),
};
/// Shrink first, slide, then grow: the face leaving the middle scales at once,
/// the one arriving waits for the slide.
const GROW: Timing = Timing {
    lasts: 0.345,
    delay: 0.22,
    easing: Easing::cubic(0.34, 1.4, 0.64, 1.0),
};
const SHRINK: Timing = Timing {
    lasts: 0.28,
    delay: 0.0,
    easing: EASE_OUT,
};

/// Where a face so far from the middle has its centre, how big it is and how bright.
fn place(offset: i64) -> (f32, f32, f32) {
    let (x, size, fade) = match offset.abs() {
        0 => (0.0, 200.0, 1.0),
        1 => (196.0, 112.0, 0.6),
        2 => (332.0, 80.0, 0.35),
        3 => (440.0, 56.0, 0.2),
        _ => (536.0, 56.0, 0.0),
    };
    (x * offset.signum() as f32, size, fade)
}

#[derive(Clone, Copy, Debug)]
struct Spot {
    x: Tween,
    size: Tween,
    fade: Tween,
}

/// It loops: faces are known by an unbounded position, not by shape, so a switch
/// slides the same ones along and a face never runs out of reach either way.
#[derive(Clone, Debug, Default)]
pub struct Carousel {
    pos: i64,
    spots: BTreeMap<i64, Spot>,
}

fn index(avatar: &Avatar) -> usize {
    let shape = avatar.shape().name;
    SHAPES.iter().position(|s| s.name == shape).unwrap_or_default()
}

fn shape_at(pos: i64) -> &'static str {
    SHAPES[pos.rem_euclid(SHAPES.len() as i64) as usize].name
}

impl Carousel {
    /// Brings `avatar`'s shape to the middle, where another is there.
    pub fn show(&mut self, avatar: &Avatar, clock: f64) {
        let at = index(avatar) as i64;
        if self.spots.is_empty() || self.pos.rem_euclid(SHAPES.len() as i64) != at {
            self.go(at, clock);
        }
    }

    fn go(&mut self, pos: i64, clock: f64) {
        self.pos = pos;
        let near = pos - FAR..=pos + FAR;
        self.spots.retain(|k, _| near.contains(k));
        for k in near {
            let (x, size, fade) = place(k - pos);
            let spot = self.spots.entry(k).or_insert(Spot {
                x: Tween::rest(x),
                size: Tween::rest(size),
                fade: Tween::rest(fade),
            });
            spot.x.go(x, SLIDE, clock);
            spot.fade.go(fade, SLIDE, clock);
            spot.size.go(size, if k == pos { GROW } else { SHRINK }, clock);
        }
    }

    /// Moves on to `clock`. Answers whether anything moved.
    pub fn frame(&mut self, clock: f64) -> bool {
        let spots = self.spots.values_mut();
        spots.fold(false, |moved, s| {
            s.x.frame(clock) | s.size.frame(clock) | s.fade.frame(clock) | moved
        })
    }
}

/// Slides `by` faces along.
pub fn turn(app: &mut App, by: i64) {
    let flow = flow::flow(app);
    let (pos, clock) = (flow.carousel.pos + by, flow.clock);
    flow.carousel.go(pos, clock);
    flow.avatar.shape = shape_at(pos).into();
}

fn done(app: &mut App, _: &mut Tx) {
    flow::go(app, Step::Colour);
}

/// Whether it took `key`.
pub fn key(app: &mut App, key: &Key, tx: &mut Tx) -> bool {
    match key {
        Key::Left => turn(app, -1),
        Key::Right => turn(app, 1),
        Key::Enter => done(app, tx),
        _ => return false,
    }
    true
}

/// The step, `t` seconds in.
pub fn page(app: &App, t: f32) -> Option<El> {
    let it = flow::shown(app)?;
    let lead = match &it.reader {
        Some(name) => format!("Hi {name}."),
        None => "Hi there.".into(),
    };
    let left = (app.window.get().size.0 - WIDE) / 2.0;
    let faces = it.carousel.spots.iter().map(|(k, spot)| {
        let offset = k - it.carousel.pos;
        let shape = shape_at(*k);
        let avatar = Avatar {
            shape: shape.into(),
            ..it.avatar.clone()
        };
        let press = move |app: &mut App, tx: &mut Tx| {
            if offset == 0 {
                done(app, tx);
            } else {
                turn(app, offset);
            }
        };
        let e = button(format!("shape/{k}"), shape, press)
            .absolute(left + (WIDE - FACE) / 2.0 + spot.x.at(it.clock), 0.0)
            .size(FACE, FACE)
            .scale(spot.size.at(it.clock) / FACE)
            .layer_opacity(spot.fade.at(it.clock))
            .child(face(app, &avatar, FACE, &format!("shape/{k}"), offset != 0));
        if offset.abs() > 3 { e.inert() } else { e }
    });
    let body = body()
        .child(headline(app, &lead, "Pick a face for your bot."))
        .child(el().w_full().h(FACE).mt(72.0).children(faces))
        .child(text("Your bot").font(line(15.0, 24.0)).color(white(0.4)).mt(24.0));
    let keys = hints([hint(&["←", "→"], "Face"), hint(&["↵"], "This one").does(done)]);
    Some(step(crate::page::rise(body, t), keys, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round() -> Avatar {
        Avatar {
            shape: SHAPES[0].name.into(),
            hue: 250.0,
            colour: Some("white".into()),
        }
    }

    #[test]
    fn it_loops_either_way_on_the_same_faces() {
        let mut it = Carousel::default();
        it.show(&round(), 0.0);
        assert_eq!(
            it.spots.keys().copied().collect::<Vec<_>>(),
            (-4..=4).collect::<Vec<_>>()
        );
        it.go(it.pos - 1, 0.0);
        assert_eq!(shape_at(it.pos), SHAPES[SHAPES.len() - 1].name);
        assert_eq!(it.spots.keys().next(), Some(&-5));
        // The shape is the one in the middle, so nothing jumps back to its own index.
        let last = Avatar {
            shape: shape_at(-1).into(),
            ..round()
        };
        it.show(&last, 0.0);
        assert_eq!(it.pos, -1);
    }

    #[test]
    fn the_face_leaving_shrinks_at_once_and_the_one_arriving_waits() {
        let mut it = Carousel::default();
        it.show(&round(), 0.0);
        it.go(1, 0.0);
        assert!(it.frame(0.0));
        let (leaving, arriving) = (it.spots[&0], it.spots[&1]);
        assert!(leaving.size.at(0.1) < 180.0);
        assert_eq!(arriving.size.at(0.2), 112.0);
        // It grows a little past its size before it settles.
        assert!(arriving.size.at(0.45) > 200.0);
        assert!(it.frame(0.6) && !it.frame(0.7));
        assert_eq!((it.spots[&0].x.at(0.7), it.spots[&1].x.at(0.7)), (-196.0, 0.0));
    }
}
