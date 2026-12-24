//! The face with every colour in a ring around it (`ColourStep`). A switch
//! fades the new colour in over the old with a small pop.

use rune::{Easing, El, Icon, Key, Tx, el, icon};
use ui_base::App;
use ui_base::faces::{Avatar, COLOURS};

use crate::flow::{self, Step};
use crate::page::{EASE_OUT, body, button, face, headline, hint, hints, rise, step};
use crate::tween::{Timing, Tween};

/// How far the ring sits from the face's centre.
const RING: f32 = 136.0;
/// How long a face takes to fade fully in or out.
const FADE: f32 = 0.3;
const POP: f64 = 0.38;
const DOT: f32 = 20.0;
const PICKED: f32 = 36.0;
/// A bare hue from `dray bot new` is in no palette slot, so it gets a face of
/// its own after the palette's.
const CUSTOM: usize = COLOURS.len();

const MOVE: Timing = Timing {
    lasts: 0.2,
    delay: 0.0,
    easing: Easing::cubic(0.4, 0.0, 0.2, 1.0),
};

/// Which of the palette `avatar` has, if any.
fn own(avatar: &Avatar) -> Option<usize> {
    let name = avatar.colour()?.name;
    COLOURS.iter().position(|c| c.name == name)
}

/// The faces drawn, bottom first, each at its own opacity: a switch in the
/// middle of a fade picks each up where it is drawn.
#[derive(Clone, Debug, Default)]
pub struct Faces {
    stack: Vec<(usize, Tween)>,
    /// The bare hue, kept for the step's life: it is what the first pick fades
    /// in over.
    custom: Option<Avatar>,
    /// When the pop began: `None` for none, or for one its first frame starts.
    popped: Option<f64>,
    popping: bool,
    dots: Vec<Tween>,
}

impl Faces {
    /// The step as it comes up on `avatar`.
    pub fn new(avatar: &Avatar) -> Faces {
        let picked = own(avatar);
        let size = |i| if Some(i) == picked { PICKED } else { DOT };
        Faces {
            stack: vec![(picked.unwrap_or(CUSTOM), Tween::rest(1.0))],
            custom: picked.is_none().then(|| avatar.clone()),
            dots: (0..COLOURS.len()).map(|i| Tween::rest(size(i))).collect(),
            ..Faces::default()
        }
    }

    /// Turns to `avatar`'s colour. With `still`, at once.
    pub fn show(&mut self, avatar: &Avatar, clock: f64, still: bool) {
        let picked = own(avatar);
        if picked.is_none() {
            self.custom = Some(avatar.clone());
        }
        for (i, dot) in self.dots.iter_mut().enumerate() {
            dot.go(if Some(i) == picked { PICKED } else { DOT }, MOVE, clock);
        }
        let shown = picked.unwrap_or(CUSTOM);
        if self.stack.last().is_some_and(|(i, fade)| *i == shown && !fade.moving()) {
            return;
        }
        if still {
            self.stack = vec![(shown, Tween::rest(1.0))];
            return;
        }
        match self.stack.iter().position(|(i, _)| *i == shown) {
            // Picked again before its fade ended: what lies over it fades back out.
            Some(k) => self.stack[k + 1..]
                .iter_mut()
                .for_each(|(_, fade)| head(fade, 0.0, clock)),
            None => self.stack.push((shown, Tween::rest(0.0))),
        }
        let fade = self.stack.iter_mut().find(|(i, _)| *i == shown);
        head(&mut fade.expect("just put there").1, 1.0, clock);
        (self.popped, self.popping) = (None, true);
    }

    /// Moves on to `clock`. Answers whether anything moved.
    pub fn frame(&mut self, clock: f64) -> bool {
        let mut moved = false;
        for dot in &mut self.dots {
            moved |= dot.frame(clock);
        }
        for (_, fade) in &mut self.stack {
            moved |= fade.frame(clock);
        }
        self.stack.retain(|(_, fade)| fade.moving() || fade.to() > 0.0);
        // One fully drawn hides every face under it.
        if let Some(full) = self.stack.iter().rposition(|(_, fade)| !fade.moving()) {
            self.stack.drain(..full);
        }
        if self.popping {
            moved = true;
            self.popping = clock - *self.popped.get_or_insert(clock) < POP;
        }
        moved
    }

    /// The pop's scale: up a little and back.
    fn scale(&self, clock: f64) -> f32 {
        let Some(began) = self.popped.filter(|_| self.popping) else {
            return 1.0;
        };
        let along = EASE_OUT.eval(((clock - began) / POP).clamp(0.0, 1.0) as f32);
        1.0 + 0.12 * along.min(1.0 - along)
    }

    fn avatar(&self, i: usize, of: &Avatar) -> Avatar {
        match (COLOURS.get(i), &self.custom) {
            (Some(colour), _) => of.with_colour(colour),
            (None, Some(custom)) => custom.clone(),
            (None, None) => of.clone(),
        }
    }
}

/// Fades from wherever it is, for as long as what is left of the way takes.
fn head(fade: &mut Tween, to: f32, clock: f64) {
    let timing = Timing {
        lasts: FADE * (to - fade.at(clock)).abs(),
        delay: 0.0,
        easing: EASE_OUT,
    };
    fade.head(to, timing, clock);
}

/// Picks the colour `i` places round the ring.
pub fn pick(app: &mut App, i: i64) {
    let still = app.window.get().reduced_motion;
    let flow = flow::flow(app);
    let colour = &COLOURS[i.rem_euclid(COLOURS.len() as i64) as usize];
    flow.avatar = flow.avatar.with_colour(colour);
    flow.colours.show(&flow.avatar, flow.clock, still);
}

fn done(app: &mut App, _: &mut Tx) {
    flow::go(app, Step::Name);
}

/// Whether it took `key`.
pub fn key(app: &mut App, key: &Key, tx: &mut Tx) -> bool {
    let at = own(&flow::flow(app).avatar).unwrap_or_default() as i64;
    match key {
        Key::Left => pick(app, at - 1),
        Key::Right => pick(app, at + 1),
        Key::Enter => done(app, tx),
        _ => return false,
    }
    true
}

/// The step, `t` seconds in.
pub fn page(app: &App, t: f32) -> Option<El> {
    let it = flow::shown(app)?;
    let colours = &it.colours;
    let top = colours.stack.len().saturating_sub(1);
    let faces = colours.stack.iter().enumerate().map(|(z, (i, fade))| {
        let avatar = colours.avatar(*i, &it.avatar);
        // One key, so they breathe and blink as one through a fade.
        let e = el()
            .key(format!("colour/{i}"))
            .absolute(0.0, 0.0)
            .size(200.0, 200.0)
            .layer_opacity(fade.at(it.clock))
            .child(face(app, &avatar, 200.0, "colour", false));
        if z == top { e } else { e.inert() }
    });
    let faces = el()
        .absolute(0.0, 0.0)
        .size(200.0, 200.0)
        .scale(colours.scale(it.clock))
        .children(faces);
    let picked = own(&it.avatar);
    let dots = COLOURS.iter().enumerate().map(|(i, colour)| {
        let on = picked == Some(i);
        let size = colours.dots.get(i).map_or(DOT, |dot| dot.at(it.clock));
        let angle = i as f32 / COLOURS.len() as f32 * std::f32::consts::TAU;
        let press = move |app: &mut App, tx: &mut Tx| {
            if on {
                done(app, tx);
            } else {
                pick(app, i as i64);
            }
        };
        button(format!("dot/{}", colour.name), colour.label, press)
            .absolute(
                100.0 + RING * angle.sin() - size / 2.0,
                100.0 - RING * angle.cos() - size / 2.0,
            )
            .size(size, size)
            .radius(size / 2.0)
            .center()
            .fill(rune::Color::srgb(colour.fill))
            .children(on.then(|| icon(&TICK, 16.0).color(rune::Color::srgb(0x0b2a14))))
    });
    let ring = el().absolute(0.0, 0.0).size(200.0, 200.0).children(dots);
    let body = body()
        .child(rise(el().child(headline(app, "Good pick.", "Now its colour.")), t))
        .child(el().size(200.0, 200.0).mt(72.0).child(faces).child(rise(ring, t)));
    let keys = hints([hint(&["←", "→"], "Colour"), hint(&["↵"], "This one").does(done)]);
    Some(step(body, keys, None))
}

static TICK: Icon = Icon::svg(
    "first-run-tick",
    r##"<svg viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
);

#[cfg(test)]
mod tests {
    use super::*;

    fn in_colour(i: usize) -> Avatar {
        Avatar::seeded("bot").with_colour(&COLOURS[i])
    }

    fn drawn(it: &Faces) -> Vec<usize> {
        it.stack.iter().map(|(i, _)| *i).collect()
    }

    #[test]
    fn a_switch_fades_in_over_the_old_which_goes_once_hidden() {
        let mut it = Faces::new(&in_colour(0));
        it.show(&in_colour(1), 0.0, false);
        assert!(it.frame(0.0));
        assert_eq!(drawn(&it), [0, 1]);
        assert!(it.scale(0.1) > 1.0);
        it.frame(0.31);
        assert_eq!(drawn(&it), [1]);
        assert!(it.frame(0.4) && !it.frame(0.5));
        assert_eq!(it.scale(0.5), 1.0);
    }

    #[test]
    fn one_picked_again_mid_fade_comes_back_from_where_it_is_drawn() {
        let mut it = Faces::new(&in_colour(0));
        it.show(&in_colour(1), 0.0, false);
        it.frame(0.0);
        let half = it.stack[1].1.at(0.1);
        assert!(half > 0.2 && half < 0.8);
        it.show(&in_colour(0), 0.1, false);
        it.frame(0.1);
        assert_eq!(it.stack[1].1.at(0.1), half);
        // The way back is shorter, and takes less long.
        it.frame(0.1 + f64::from(FADE * half) + 0.001);
        assert_eq!(drawn(&it), [0]);
    }

    #[test]
    fn a_bare_hue_has_a_face_of_its_own_until_a_pick_covers_it() {
        let bare = Avatar {
            shape: "round".into(),
            hue: 137.0,
            colour: None,
        };
        let mut it = Faces::new(&bare);
        assert_eq!(drawn(&it), [CUSTOM]);
        assert_eq!(it.avatar(CUSTOM, &in_colour(2)), bare);
        assert!(it.dots.iter().all(|d| d.to() == DOT));
        it.show(&in_colour(2), 0.0, false);
        assert_eq!(drawn(&it), [CUSTOM, 2]);
    }

    #[test]
    fn less_motion_swaps_it_at_once() {
        let mut it = Faces::new(&in_colour(0));
        it.show(&in_colour(3), 0.0, true);
        assert_eq!((drawn(&it), it.popping), (vec![3], false));
    }
}
