//! A bot's face as an element: an upright body and two pill eyes, moving as its mood
//! says and following the pointer. It moves without rebuilding a view, and an idle one
//! asks for no frames.

use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::Location;
use std::rc::{Rc, Weak};

use rune::{Color, El, LineCap, Live, LiveRev, Pixels, Shape as Drawing, canvas_with_live, el};
use ui_theme::Theme;

use crate::avatar::{Avatar, Shape};
use crate::clock::{self, Mover, Seen};
use crate::grown::Grown;
use crate::motion::{Affine, Fade, Follow, Pace, Pose, compose, eye_transform, phase, typing_dot};
use crate::paint::{self, Finish, Ink};

/// What a face is doing. Drives its motion.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mood {
    #[default]
    Idle,
    /// Awake, `0.0` calm to `1.0` lively.
    Alive(f32),
    /// Its eyes turned into three typing dots.
    Working,
}

/// What a bot's face shows for its chat: typing while it works, awake while a card
/// waits on the reader, barely awake over an unread reply, else still.
pub fn face_of(busy: bool, asking: bool, unread: bool) -> Mood {
    match (busy, asking, unread) {
        (true, ..) => Mood::Working,
        (_, true, _) => Mood::Alive(0.5),
        (_, _, true) => Mood::Alive(0.0),
        _ => Mood::Idle,
    }
}

/// How a face moves: at chat-header and dialog sizes in full, at row sizes a little,
/// where the same motion reads as twitching.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Motion {
    /// Never moves and never follows the pointer: for faces drawn by the dozen.
    Still,
    Subtle,
    Full,
    /// Subtle up to 20 points, else full.
    #[default]
    Auto,
}

const ROW_SIZE: f32 = 20.0;

/// A bot's face to draw.
pub struct Face {
    seed: String,
    avatar: Avatar,
    size: f32,
    mood: Mood,
    motion: Motion,
    clock: Option<f64>,
    rare: bool,
    finish: Option<Finish>,
    key: String,
    drawn_at: &'static Location<'static>,
}

impl Face {
    /// The face `avatar` picks, or without one the face `seed` gives. The seed is the
    /// bot's id, and sets where in its breath the face starts.
    #[track_caller]
    pub fn new(seed: impl Into<String>, avatar: Option<&Avatar>) -> Face {
        let seed = seed.into();
        Face {
            avatar: avatar.cloned().unwrap_or_else(|| Avatar::seeded(&seed)),
            seed,
            size: 16.0,
            mood: Mood::Idle,
            motion: Motion::Auto,
            clock: None,
            rare: false,
            finish: None,
            key: String::new(),
            drawn_at: Location::caller(),
        }
    }

    /// How wide and high, in points: 16 unless said.
    pub fn size(self, size: f32) -> Face {
        Face { size, ..self }
    }

    /// What it is doing: idle unless said.
    pub fn mood(self, mood: Mood) -> Face {
        Face { mood, ..self }
    }

    /// How much it moves.
    pub fn motion(self, motion: Motion) -> Face {
        Face { motion, ..self }
    }

    /// Never moves: a face that says who, not what they are doing.
    pub fn still(self) -> Face {
        self.motion(Motion::Still)
    }

    /// Breathes and glances as if it had started at `since`, a [`crate::now`], so faces
    /// drawn one after another stay in step. The blink still counts from it waking, so
    /// one taking over never arrives blinking.
    pub fn clock(self, since: f64) -> Face {
        Face {
            clock: Some(since),
            ..self
        }
    }

    /// Blinks half as often at the same speed.
    pub fn rare_blink(self) -> Face {
        Face { rare: true, ..self }
    }

    /// Painted this way, whatever [`crate::set_finish`] says.
    pub fn finish(self, finish: Finish) -> Face {
        Face {
            finish: Some(finish),
            ..self
        }
    }

    /// Tells apart faces of one seed and size drawn by the same line of code, as in a list
    /// of one bot's messages or a picker's shapes. Without it they move as one.
    pub fn key(self, key: impl Into<String>) -> Face {
        Face {
            key: key.into(),
            ..self
        }
    }

    fn pace(&self) -> Option<Pace> {
        let subtle = match self.motion {
            Motion::Still => return None,
            Motion::Auto => self.size <= ROW_SIZE,
            motion => motion == Motion::Subtle,
        };
        let pace = match self.mood {
            Mood::Working => None,
            Mood::Alive(pace) => Some(pace),
            Mood::Idle => Some(0.5),
        };
        Some(Pace::new(subtle, pace, self.rare))
    }

    /// The face as an element.
    pub fn el(self, look: &Theme) -> El {
        let size = self.size;
        let name = format!("face/{}/{}/{size}/{}", self.seed, self.key, self.drawn_at);
        let pace = self.pace();
        let alive = Alive::named(&name, &self, pace);
        let finish = self.finish.unwrap_or_else(paint::finish);
        let px = (size * clock::scale()).round().clamp(1.0, 1024.0) as u32;
        let body = paint::body(&self.avatar, look.dark, finish, px);
        let (shape, ink) = (self.avatar.shape(), paint::ink(&self.avatar, look.dark, finish));

        // Asleep it shares the picture every body like it has.
        let (body, room) = match pace.is_some() && self.mood != Mood::Idle {
            true => alive.own(body),
            false => alive.share(body),
        };
        let wide = size + 2.0 * size * room;

        let drawn = alive.clone();
        let eyes = canvas_with_live(&alive.rev, move |_, _, drawing| {
            drawn.seen.paint();
            let now = drawn.at(clock::now());
            draw_eyes(drawing, size, shape, ink, &now, drawn.drawn_at(&now))
        });
        let full = |e: El| e.absolute(0.0, 0.0).size(size, size);
        let figure = full(el())
            .live_scale(&alive.scale)
            .child(el().absolute(-size * room, -size * room).size(wide, wide).pixels(&body))
            .child(full(eyes));
        let shown = alive.clone();
        let holder = el()
            .key(name)
            .a11y_hidden()
            .size(size, size)
            .child(figure)
            .on_visible_any(move |on, tx| {
                if on {
                    shown.seen.paint();
                    tx.wake_at(tx.clock());
                }
                tx.live_only();
            });
        if pace.is_none() {
            return holder;
        }
        let home = alive.clone();
        holder
            .on_pointer_move_any(move |at, tx| {
                if !clock::reduced() && at.w > 0.0 && at.h > 0.0 {
                    alive.look_at(Pose::toward((at.x / at.w - 0.5) * 2.0, (at.y / at.h - 0.5) * 2.0));
                    tx.wake_at(tx.clock());
                }
                tx.live_only();
            })
            .on_hover_change_any(move |over, tx| {
                if !over {
                    home.look_away();
                    tx.wake_at(tx.clock());
                }
                tx.live_only();
            })
    }
}

/// A face on screen and where it is in its motion.
struct Alive {
    rev: LiveRev,
    /// What Rune scales it by: its growth under the pointer, and its breath too with no
    /// `body` to draw that in.
    scale: Live<f32>,
    /// While it breathes.
    body: RefCell<Option<Grown>>,
    seen: Seen,
    state: RefCell<State>,
}

#[derive(Clone, Copy)]
struct State {
    /// None for a face that never moves.
    pace: Option<Pace>,
    mood: Mood,
    phase: f64,
    clock: Option<f64>,
    /// When it woke, when it started work, and how long its breath has been held since.
    woke: f64,
    began: f64,
    held: f64,
    /// Since when the pointer has been holding its breath.
    rolling: Option<f64>,
    follow: Follow,
    resting: bool,
    fade: Fade,
    last: f64,
    moving: bool,
}

/// A face at one moment, in the 100-unit box.
struct Now {
    scale: f32,
    glance: f32,
    lids: f32,
    look: Option<Pose>,
    /// 0 with its eyes open, 1 with typing dots in their place.
    typing: f32,
    /// How high each dot is, and its opacity.
    dots: [(f32, f32); 3],
}

thread_local! {
    static FACES: RefCell<HashMap<String, Weak<Alive>>> = RefCell::default();
}

impl Alive {
    fn named(name: &str, face: &Face, pace: Option<Pace>) -> Rc<Alive> {
        let kept = FACES.with_borrow(|all| all.get(name).and_then(Weak::upgrade));
        let alive = kept.unwrap_or_else(|| {
            let now = clock::now();
            let alive = Rc::new(Alive {
                rev: LiveRev::new(),
                scale: Live::new(1.0),
                body: RefCell::default(),
                seen: Seen::default(),
                state: RefCell::new(State {
                    pace,
                    mood: face.mood,
                    phase: phase(&face.seed),
                    clock: face.clock,
                    woke: now,
                    began: now,
                    held: 0.0,
                    rolling: None,
                    follow: Follow::default(),
                    resting: true,
                    fade: Fade::settled(face.mood == Mood::Working),
                    last: now,
                    moving: false,
                }),
            });
            alive.resize();
            clock::join(&(alive.clone() as Rc<dyn Mover>));
            FACES.with_borrow_mut(|all| {
                all.retain(|_, a| a.strong_count() > 0);
                all.insert(name.to_string(), Rc::downgrade(&alive));
            });
            alive
        });
        alive.become_(face, pace);
        alive
    }

    /// A picture of `body` of its own, to breathe in, and the room around it.
    fn own(&self, body: Pixels) -> (Pixels, f32) {
        let mut own = self.body.borrow_mut();
        if !own.as_ref().is_some_and(|own| own.is_of(&body)) {
            *own = Grown::new(&body);
        }
        let shown = own.as_ref().map_or((body, 0.0), |own| {
            let (picture, room) = own.picture();
            (picture.clone(), room)
        });
        drop(own);
        self.resize();
        shown
    }

    fn share(&self, body: Pixels) -> (Pixels, f32) {
        self.body.take();
        self.resize();
        (body, 0.0)
    }

    /// How much of its size at `now` its own drawing has in it. The pointer's growth is
    /// left to Rune, for it takes a face past the room its picture has.
    fn drawn_at(&self, now: &Now) -> f32 {
        match now.look.is_none() && self.body.borrow().is_some() {
            true => now.scale,
            false => 1.0,
        }
    }

    fn resize(&self) {
        let now = self.at(clock::now());
        let drawn = self.drawn_at(&now);
        if let Some(body) = &*self.body.borrow() {
            body.grow(drawn);
        }
        self.scale.set(now.scale / drawn);
    }

    /// Takes on what the view now says of it. A change of mood is what starts and stops it.
    fn become_(&self, face: &Face, pace: Option<Pace>) {
        let now = clock::now();
        let mut s = self.state.borrow_mut();
        let was = (s.mood, s.pace.is_some());
        s.pace = pace;
        s.clock = face.clock;
        s.mood = face.mood;
        if was == (face.mood, pace.is_some()) {
            return;
        }
        let awake = |mood, moves| moves && mood != Mood::Idle;
        // Going from one waking mood to another carries on the same breath.
        if awake(face.mood, pace.is_some()) && !awake(was.0, was.1) {
            s.woke = now;
            s.held = 0.0;
            s.rolling = s.rolling.map(|_| now);
        }
        let works = face.mood == Mood::Working;
        if works && (was.0 != Mood::Working || !was.1) {
            s.began = now;
        }
        s.fade.turn(works, now);
        drop(s);
        // A frame of its own, since what asked for this one may be the last.
        self.rev.bump();
    }

    fn look_at(&self, target: Pose) {
        let mut s = self.state.borrow_mut();
        let now = clock::now();
        if s.resting {
            s.last = now;
        }
        s.resting = false;
        s.follow.target = target;
        s.rolling.get_or_insert(now);
    }

    fn look_away(&self) {
        let mut s = self.state.borrow_mut();
        if s.rolling.is_some() {
            if s.resting {
                s.last = clock::now();
            }
            s.resting = false;
            s.follow.target = Pose::default();
        }
    }

    fn at(&self, now: f64) -> Now {
        let s = self.state.borrow();
        let pace = s.pace.filter(|_| s.mood != Mood::Idle && !clock::reduced());
        // Its breath waits where it is while the pointer holds the face.
        let breath = match s.clock {
            Some(since) => s.rolling.unwrap_or(now) - s.held - since,
            None => s.rolling.unwrap_or(now) - s.held - s.woke + s.phase,
        };
        let blink = now - s.woke + if s.clock.is_some() { 0.0 } else { s.phase };
        let grow = 1.0 + s.follow.pose.grow / 100.0;
        let types = pace.is_some() && s.mood == Mood::Working;
        Now {
            scale: pace.map_or(1.0, |p| p.breath(breath)) * grow,
            glance: pace.map_or(0.0, |p| p.glance(breath)),
            lids: pace.map_or(1.0, |p| p.lids(blink)),
            look: s.rolling.map(|_| s.follow.pose),
            typing: s.fade.at(now),
            dots: std::array::from_fn(|i| match types {
                true => typing_dot(i, now - s.began),
                false => (0.0, 1.0),
            }),
        }
    }
}

impl Mover for Alive {
    fn tick(&self, now: f64) -> Option<f64> {
        let mut s = self.state.borrow_mut();
        let awake = s.pace.is_some() && s.mood != Mood::Idle && !clock::reduced();
        if awake && let Some(again) = self.seen.off(now) {
            return Some(again);
        }
        if !s.resting {
            let dt = now - s.last;
            s.last = now;
            s.resting = s.follow.step(dt);
            if s.resting && s.follow.target == Pose::default() {
                s.follow = Follow::default();
                s.held += s.rolling.take().map_or(0.0, |since| now - since);
            }
        }
        let moving = awake || !s.resting || s.fade.moving(now);
        // One more once it stops, for where it came to rest.
        let draws = std::mem::replace(&mut s.moving, moving) || moving;
        drop(s);
        if draws {
            self.redraw();
        }
        moving.then_some(now)
    }

    fn redraw(&self) {
        self.seen.ask(clock::now());
        self.resize();
        self.rev.bump();
    }
}

/// How many bands an eye's sides fall in.
const SIDE: usize = 8;

/// A pill, or a circle where it is as wide as it is high, from the top down: at each
/// height, half its width there. Its very tips are cut flat, for a sliver comes out
/// darker than it should. `turn` is how finely its caps turn.
fn pill([_, y, w, h]: [f32; 4], turn: usize) -> impl Iterator<Item = (f32, f32)> {
    let r = w.min(h) / 2.0;
    let cap = move |i: usize| {
        let (sin, cos) = ((i + 1) as f32 / (turn + 1) as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
        // Half way between the cut and the tip, so the pill keeps its height.
        (r * sin, r - r * if i == 0 { (1.0 + cos) / 2.0 } else { cos })
    };
    let top = (0..=turn).map(move |i| (y + cap(i).1, cap(i).0));
    let sides = if h - 2.0 * r > 0.01 { SIDE } else { 1 };
    let side = (1..sides).map(move |i| (y + r + (h - 2.0 * r) * i as f32 / sides as f32, r));
    let foot = (0..=turn).rev().map(move |i| (y + h - cap(i).1, cap(i).0));
    top.chain(side).chain(foot)
}

fn put(m: Affine, [x, y]: [f32; 2]) -> [f32; 2] {
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}

/// A line with round ends, or a dot where both are one point.
pub(crate) fn dash(drawing: Drawing, [a, b]: [[f32; 2]; 2], width: f32, ink: Color) -> Drawing {
    drawing.line(a, b, width, LineCap::Round, ink)
}

/// Scales about `centre`, then moves by `dx`, `dy`.
fn about([cx, cy]: [f32; 2], sx: f32, sy: f32, dx: f32, dy: f32) -> Affine {
    [sx, 0.0, 0.0, sy, cx - sx * cx + dx, cy - sy * cy + dy]
}

fn fill(drawing: Drawing, rect: [f32; 4], m: Affine, ink: Ink, opacity: f32, turn: usize) -> Drawing {
    if opacity <= 0.0 {
        return drawing;
    }
    let [x, y, w, h] = rect;
    let upright = m[1] == 0.0 && m[2] == 0.0 && (m[0] - m[3]).abs() < 1e-4;
    if let (true, Ink::Flat(c)) = (upright, ink) {
        // At rest it is a thick line with round ends, which Rune draws finest. A rounded
        // box would jump from pixel to pixel as it moves.
        let r = w / 2.0;
        let ends = [y + r, y + h - r].map(|y| put(m, [x + r, y]));
        return dash(drawing, ends, w * m[0], ui_theme::fade(c, opacity));
    }
    let across = |(y, half): (f32, f32)| [-half, half].map(|dx| put(m, [x + w / 2.0 + dx, y]));
    // In bands, for Rune cuts a long thin polygon into slivers whose edges come out
    // ragged, and a band can carry its own share of the glow.
    let (mut points, mut inks) = (Vec::new(), Vec::new());
    for (above, below) in pill(rect, turn).zip(pill(rect, turn).skip(1)) {
        if below.0 - above.0 < 1e-4 {
            continue;
        }
        let ([a, b], [c, d]) = (across(above), across(below));
        let tint = match ink {
            Ink::Flat(c) => ui_theme::fade(c, opacity),
            Ink::Glow => {
                let down = ((above.0 + below.0) / 2.0 - y) / h;
                Color::WHITE.alpha((0.95 - 0.23 * down) * opacity)
            }
        };
        points.extend([a, b, d, a, d, c]);
        inks.extend([tint; 2]);
    }
    drawing.triangles(points, inks)
}

/// `scale` is how much of the face's own growth to draw them at.
fn draw_eyes(mut drawing: Drawing, size: f32, shape: &Shape, ink: Ink, now: &Now, scale: f32) -> Drawing {
    let [w, h, gap, centre] = shape.eyes;
    // In points, not in a view box, which Rune scales a line's ends by but not its width.
    let k = size / 100.0 * scale;
    let edge = (size - 100.0 * k) / 2.0;
    let glance = [k, 0.0, 0.0, k, edge + now.glance * k, edge];
    // A big face shows the corners a small one hides. As many whatever its scale: Rune
    // swaps what it draws alone only while that stays the same number of pieces.
    let turn = |w: f32| ((w * size / 100.0) as usize).clamp(6, 24);
    let looking = |at: [f32; 2]| match now.look {
        Some(look) => compose(glance, eye_transform(at, look)),
        None => glance,
    };
    let typing = now.typing;
    for (side, x) in [(-1.0, 50.0 - gap / 2.0 - w), (1.0, 50.0 + gap / 2.0)] {
        let at = [x + w / 2.0, centre];
        let shut = about(at, 1.0, (1.0 - 0.54 * typing) * now.lids, 2.2 * side * typing, 0.0);
        let rect = [x, centre - h / 2.0, w, h];
        drawing = fill(drawing, rect, compose(looking(at), shut), ink, 1.0 - typing, turn(w));
    }
    if typing > 0.0 {
        // A dot a little wider than an eye, the outer two a little past where the eyes were.
        let r = w * 0.54;
        let step = (gap + w) / 2.0 + 3.0 * (w / 12.0);
        let middle = [50.0, centre];
        let m = compose(
            looking(middle),
            about(middle, 0.6 + 0.4 * typing, 0.6 + 0.4 * typing, 0.0, 0.0),
        );
        for (i, (up, opacity)) in now.dots.iter().enumerate() {
            let x = 50.0 + (i as f32 - 1.0) * step;
            let risen = compose(m, [1.0, 0.0, 0.0, 1.0, 0.0, *up]);
            let rect = [x - r, centre - r, 2.0 * r, 2.0 * r];
            drawing = fill(drawing, rect, risen, ink, opacity * typing, turn(2.0 * r));
        }
    }
    drawing
}

#[cfg(test)]
#[path = "face_tests.rs"]
mod tests;
