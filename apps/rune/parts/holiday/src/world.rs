//! Everything that moves in the scene (`world.ts`), in points from the bottom
//! left of the page. It draws nothing: `draw` lists what is where, back to front.

use std::f64::consts::PI;

use crate::atlas::{Atlas, Cut, Who};
use crate::fit::{Fit, Rect, WIDE, fit};
use crate::rng::Rng;

/// Seconds the opening plays for.
pub const OPENING: f64 = 20.0;
/// Snow is let go for this much of it, so the last flake is down by its end.
const SNOWS: f64 = 12.5;
/// How far the front of the ground slides against the cursor and the back of it
/// along with it. The pictures run 30 past the page at each side.
const FRONT: f64 = 29.0;
const BACK: f64 = -17.0;
/// Where the ground is as far off as it gets, up the page.
const FAR_UP: f64 = 150.0;

const LAMP: [[f64; 3]; 6] = [
    [1.0, 74.0 / 255.0, 60.0 / 255.0],
    [1.0, 186.0 / 255.0, 84.0 / 255.0],
    [70.0 / 255.0, 226.0 / 255.0, 110.0 / 255.0],
    [84.0 / 255.0, 140.0 / 255.0, 1.0],
    [1.0, 92.0 / 255.0, 170.0 / 255.0],
    [1.0, 190.0 / 255.0, 96.0 / 255.0],
];
pub const STAR: usize = 5;
pub const MAX_LAMPS: usize = 24;

/// A cell of trodden snow, and how long it takes to fill, in seconds.
pub const CELL: f64 = 3.0;
const FILLS: f64 = 7.0;
/// How far the cursor goes for each bit of powder it lifts.
const STEP: f64 = 4.0;
/// The most dots one layer draws.
const DOTS: usize = 900;

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}
fn unit(v: f64) -> f64 {
    clamp(v, 0.0, 1.0)
}
fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}
/// Up and back down over 0 to 1, resting at the top for `hold` of it.
fn swell(t: f64, hold: f64) -> f64 {
    ease(unit(t.min(1.0 - t) / ((1.0 - hold) / 2.0)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Default)]
struct Spring {
    v: f64,
    at: f64,
    to: f64,
}

impl Spring {
    fn new(at: f64) -> Spring {
        Spring { v: 0.0, at, to: at }
    }
    fn step(&mut self, dt: f64, stiff: f64, damp: f64) {
        self.v += ((self.to - self.at) * stiff - self.v * damp) * dt;
        self.at += self.v * dt;
    }
    /// Close enough that nobody could see it move.
    fn still(&mut self, near: f64) -> bool {
        if (self.to - self.at).abs() > near || self.v.abs() > near * 6.0 {
            return false;
        }
        self.at = self.to;
        self.v = 0.0;
        true
    }
}

struct Lamp {
    x: f64,
    y: f64,
    c: usize,
    from: f64,
    bright: f64,
    phase: f64,
}

struct Pine {
    i: usize,
    x: f64,
    foot: f64,
    tall: f64,
    y: f64,
    left: bool,
    lean: Spring,
    shiver: f64,
    load: f64,
    shook: f64,
    lamps: Vec<Lamp>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Wave,
    Tip,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Act {
    what: What,
    t: f64,
}

struct Man {
    who: Who,
    x: f64,
    y: f64,
    yaw: Spring,
    pitch: Spring,
    lean: Spring,
    /// What it is doing, and for how long it has been.
    act: Option<Act>,
    over: bool,
    last: What,
    shut: f64,
    blink_in: f64,
}

impl Man {
    fn act(&mut self, what: Option<What>) {
        if self.act.is_some() {
            return;
        }
        self.last = what.unwrap_or(if self.who == Who::Small || self.last == What::Tip {
            What::Wave
        } else {
            What::Tip
        });
        self.act = Some(Act {
            what: self.last,
            t: 0.0,
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Falls and lies.
    Flake,
    /// A clump off a bough.
    Clump,
    Puff,
}

#[derive(Clone, Copy, PartialEq)]
enum Where {
    /// Behind it all.
    Back,
    /// Behind the snowmen.
    Middle,
    Front,
}

#[derive(Clone, Copy)]
struct Bit {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    size: f64,
    a: f64,
    age: f64,
    life: f64,
    floor: f64,
    kind: Kind,
    place: Where,
    sway: f64,
    soft: bool,
}

struct Pulse {
    x: f64,
    y: f64,
    t: f64,
    strong: f64,
    speed: f64,
}

/// How a part is held: moved whole, bent from its foot, shaken and turned.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub push: [f64; 2],
    /// Its foot, its height, how far its top leans and how that grows.
    pub bend: [f64; 4],
    pub wag: [f64; 3],
    /// About a point, in radians.
    pub spin: [f64; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glows {
    Snow,
    Light,
    Haze,
}

#[derive(Clone, Copy, Debug)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    /// Across, in points.
    pub size: f64,
    pub a: f64,
    pub c: [f64; 3],
    pub glows: Glows,
}

/// A dressed tree's lamps as x, y and how bright, with the same tree unlit.
pub struct Lit {
    pub off: Cut,
    pub lamps: Vec<[f64; 3]>,
}

/// A head part way between the four pictures nearest its turn.
pub struct Head {
    pub cuts: [Cut; 4],
    /// How much of each, and how far short of the turn it is.
    pub turns: [[f64; 3]; 4],
    pub mid: [f64; 2],
    pub r: f64,
    pub shut: f64,
    pub eyes: [[f64; 2]; 2],
}

// A handful are made each frame, so a box apiece would cost more than the room.
#[allow(clippy::large_enum_variant)]
pub enum Item {
    Dot(Dot),
    /// Half the ground, slid more at the front than at the back.
    Ground {
        cut: Cut,
        rect: Rect,
        right: bool,
    },
    Part {
        cut: Cut,
        rect: Rect,
        pose: Pose,
        lit: Option<Lit>,
    },
    Head {
        rect: Rect,
        pose: Pose,
        head: Head,
    },
}

/// How the ground slides: at the page's foot, `high` up, and how high that is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lean {
    pub front: f64,
    pub back: f64,
    pub high: f64,
}

pub struct World {
    rng: Rng,
    pub w: f64,
    pub h: f64,
    k: f64,
    seam: f64,
    pines: Vec<Pine>,
    men: Vec<Man>,
    bits: Vec<Bit>,
    pulses: Vec<Pulse>,
    look: Spring,
    wind: f64,
    t: f64,
    opening: f64,
    at: Option<Point>,
    was: Option<Point>,
    /// Seconds since the cursor last moved, and since it was last on the page.
    idle: f64,
    away: f64,
    greeted: f64,
    fell: f64,
    shed: f64,
    blown: usize,
    told: usize,
    pub cols: usize,
    pub rows: usize,
    trod: Vec<f32>,
    /// How deep the snow is trodden, a byte a cell, bottom row first.
    pub bytes: Vec<u8>,
    treads: Option<[usize; 4]>,
    pub night: bool,
    /// Whether anything still moves.
    pub awake: bool,
}

/// When the wind gets up in the opening.
const BLOWS: [f64; 3] = [2.6, 8.4, 13.6];
/// Who does what then, in seconds.
const CUES: [(f64, Who, What); 4] = [
    (5.2, Who::Small, What::Wave),
    (7.4, Who::Big, What::Tip),
    (12.2, Who::Big, What::Wave),
    (14.4, Who::Small, What::Wave),
];

impl World {
    pub fn new(rng: Rng) -> World {
        World {
            rng,
            w: 0.0,
            h: 0.0,
            k: 1.0,
            seam: 0.0,
            pines: Vec::new(),
            men: Vec::new(),
            bits: Vec::new(),
            pulses: Vec::new(),
            look: Spring::default(),
            wind: 0.0,
            t: 0.0,
            opening: 0.0,
            at: None,
            was: None,
            idle: 9.0,
            away: 9.0,
            greeted: -9.0,
            fell: 0.0,
            shed: 0.0,
            blown: 0,
            told: 0,
            cols: 0,
            rows: 0,
            trod: Vec::new(),
            bytes: Vec::new(),
            treads: None,
            night: true,
            awake: true,
        }
    }

    pub fn resize(&mut self, w: f64, h: f64) {
        let Fit { k, x } = fit(w);
        (self.w, self.h, self.k, self.seam) = (w, h, k, x);
        let atlas = Atlas::get();
        let mut pines: Vec<Pine> = atlas
            .pines
            .iter()
            .map(|p| {
                let left = p.foot[0] < WIDE / 2.0;
                let mut lamps: Vec<_> = atlas.lamps.iter().filter(|l| l.3 == p.i).collect();
                lamps.sort_by(|a, b| a.1.total_cmp(&b.1));
                let skip = lamps.len().saturating_sub(MAX_LAMPS);
                let lamps = lamps[skip..]
                    .iter()
                    .enumerate()
                    .map(|(n, l)| Lamp {
                        x: self.pin_to(l.0, left),
                        y: l.1 * k,
                        c: l.2,
                        from: 0.0,
                        bright: 0.0,
                        phase: n as f64 * 2.4,
                    })
                    .collect();
                Pine {
                    i: p.i,
                    x: self.pin_to(p.foot[0], left),
                    foot: p.foot[1] * k,
                    tall: p.tall * k,
                    y: p.y,
                    left,
                    lean: Spring::default(),
                    shiver: 0.0,
                    load: 1.0,
                    shook: 0.0,
                    lamps,
                }
            })
            // Past where the halves meet, a tree belongs to ground that is not drawn.
            .filter(|p| if p.left { p.x < x } else { p.x > x })
            .collect();
        pines.sort_by(|a, b| b.y.total_cmp(&a.y));
        for (n, l) in pines.iter_mut().flat_map(|p| &mut p.lamps).enumerate() {
            l.from = 1.4 + 0.17 * n as f64;
        }
        self.pines = pines;
        if self.men.is_empty() {
            for who in [Who::Big, Who::Small] {
                let blink_in = self.rng.between(1.0, 3.0);
                self.men.push(Man {
                    who,
                    x: 0.0,
                    y: 0.0,
                    yaw: Spring::new(atlas.man(who).turn.to_degrees()),
                    pitch: Spring::default(),
                    lean: Spring::default(),
                    act: None,
                    over: false,
                    last: What::Wave,
                    shut: 0.0,
                    blink_in,
                });
            }
        }
        for n in 0..self.men.len() {
            let foot = atlas.man(self.men[n].who).foot;
            self.men[n].x = self.pin_to(foot[0], false);
            self.men[n].y = foot[1] * k;
        }
        self.cols = (w / CELL).ceil() as usize;
        self.rows = ((FAR_UP * k) / CELL).ceil() as usize;
        self.trod = vec![0.0; self.cols * self.rows];
        self.bytes = vec![0; self.cols * self.rows];
        self.treads = None;
        if self.opening < SNOWS && self.bits.is_empty() {
            for _ in 0..70 {
                let up = self.rng.between(0.15, 1.0);
                self.flake(up);
            }
        }
    }

    /// A place in the scene on this page: each half keeps to its own side.
    fn pin_to(&self, x: f64, left: bool) -> f64 {
        if left { x * self.k } else { self.w - (WIDE - x) * self.k }
    }

    /// How far what stands `foot` up the page slides.
    fn slide(&self, foot: f64) -> f64 {
        -self.look.at * (FRONT + (BACK - FRONT) * clamp(foot / (FAR_UP * self.k), 0.0, 1.2)) * self.k
    }

    /// The top of the snow at a place across the page.
    fn crest(&self, x: f64) -> f64 {
        let sx = if x < self.seam {
            x / self.k
        } else {
            WIDE - (self.w - x) / self.k
        };
        let crest = &Atlas::get().crest;
        let n = clamp(((sx + 30.0) / 10.0).round(), 0.0, crest.len() as f64 - 1.0);
        crest[n as usize] * self.k
    }

    /// The cursor, or none once it is off the page.
    pub fn point(&mut self, at: Option<Point>) {
        if let (Some(at), None) = (at, self.at) {
            self.enter(at);
        }
        self.at = at;
        if at.is_none() {
            self.was = None;
        }
    }

    /// Coming onto the page is all it takes: the lights run away from the side
    /// it came in by, the snowmen look, and one of them says hello.
    fn enter(&mut self, at: Point) {
        let from_left = at.x < self.w / 2.0;
        if self.away > 1.0 {
            let x = if from_left { 0.0 } else { self.w };
            self.pulses.push(Pulse {
                x,
                y: 60.0,
                t: 0.0,
                strong: 1.1,
                speed: 900.0,
            });
        }
        if self.t - self.greeted < 9.0 {
            return;
        }
        self.greeted = self.t;
        self.blow(if from_left { 1.0 } else { -1.0 }, 0.7);
        let n = usize::from(self.rng.next() >= 0.5);
        if let Some(m) = self.men.get_mut(n) {
            m.act(None);
        }
    }

    /// Wind through every tree, reaching each as it gets there.
    fn blow(&mut self, way: f64, strong: f64) {
        self.wind += way * 60.0 * strong;
        for p in &mut self.pines {
            p.lean.v += way * strong * self.rng.between(34.0, 60.0);
            p.shiver = p.shiver.max(strong * 0.7);
        }
    }

    pub fn step(&mut self, dt: f64) {
        self.t += dt;
        let played = self.opening < OPENING;
        if played {
            self.opening = OPENING.min(self.opening + dt);
        }
        self.idle += dt;
        self.away = if self.at.is_some() { 0.0 } else { self.away + dt };
        self.cursor(dt);
        if played {
            self.open(dt);
        }
        self.wind *= (-dt * 1.4).exp();

        self.look.to = match self.at {
            Some(at) => clamp((at.x / self.w) * 2.0 - 1.0, -1.0, 1.0),
            None if played => (self.opening * 0.5).sin() * 0.34 * swell(self.opening / OPENING, 0.7),
            None => 0.0,
        };
        self.look.step(dt, 34.0, 11.0);
        // Each is run, whatever the ones before it said.
        self.awake = [
            !self.look.still(0.0015) || played,
            self.sway(dt),
            self.shine(dt),
            self.live(dt),
            self.fall(dt),
            self.fill(dt),
        ]
        .contains(&true);
    }

    fn cursor(&mut self, dt: f64) {
        let Some(at) = self.at else { return };
        let was = self.was;
        let (dx, dy) = was.map_or((0.0, 0.0), |was| (at.x - was.x, at.y - was.y));
        if let Some(was) = was.filter(|_| dx.hypot(dy) > 0.3) {
            self.idle = 0.0;
            let vx = clamp(dx / dt, -1600.0, 1600.0);
            self.wind += clamp(dx, -50.0, 50.0) * 0.35;
            for n in 0..self.pines.len() {
                self.brush(n, was, at, vx);
            }
            self.tread(was, at);
            self.powder(was, dx, dy, vx, clamp(dy / dt, -1600.0, 1600.0));
        }
        for n in 0..self.men.len() {
            let a = Atlas::get().man(self.men[n].who);
            let k = self.k;
            let x = self.men[n].x + self.slide(self.men[n].y);
            let m = &mut self.men[n];
            let over =
                (at.x - x).abs() < a.r[0] * k * 1.25 && at.y > m.y - 6.0 && at.y < a.head[1] * k + a.r[2] * 2.6 * k;
            if over && !m.over {
                m.act(None);
                m.lean.v += clamp(dx * 3.0, -46.0, 46.0);
                m.blink_in = 0.08;
            }
            m.over = over;
        }
        self.was = Some(at);
    }

    /// Fine snow drawn along behind the cursor: it drifts on after it, slows and
    /// sinks. Mostly haze too soft to have an edge, with a few flakes in it.
    fn powder(&mut self, from: Point, dx: f64, dy: f64, vx: f64, vy: f64) {
        self.shed = (self.shed + dx.hypot(dy)).min(30.0 * STEP);
        while self.shed > STEP {
            self.shed -= STEP;
            let u = self.rng.next();
            let (x, y) = (from.x + dx * u, from.y + dy * u);
            if y < self.crest(x) {
                continue;
            }
            let k = self.k;
            let dim = if self.night { 1.0 } else { 0.7 };
            let r = &mut self.rng;
            let soft = r.next() < 0.6;
            let pull = r.between(0.04, 0.16);
            let wide = if soft { 14.0 } else { 24.0 };
            let off = |r: &mut Rng| (r.next() + r.next() + r.next() - 1.5) * wide;
            self.bits.push(Bit {
                x: x + off(r),
                y: y + off(r),
                vx: vx * pull + r.between(-9.0, 9.0),
                vy: vy * pull + r.between(-8.0, 10.0),
                size: if soft {
                    r.between(24.0, 42.0)
                } else {
                    1.2 + 2.6 * r.next().powi(2)
                },
                a: if soft {
                    r.between(0.042, 0.066) * dim
                } else {
                    r.between(0.25, 0.75)
                },
                age: 0.0,
                life: if soft { r.between(0.8, 1.7) } else { r.between(1.1, 2.8) },
                floor: r.between(20.0, 80.0) * k,
                kind: Kind::Flake,
                place: Where::Front,
                sway: r.between(0.0, 6.0),
                soft,
            });
        }
    }

    /// How the opening goes: snow, the lights one by one, and two snowmen with
    /// each other for company until somebody comes.
    fn open(&mut self, dt: f64) {
        let t = self.opening;
        if t < SNOWS {
            self.fell += dt * (self.w * self.h) / 62000.0 * swell(t / SNOWS, 0.75);
            while self.fell > 1.0 {
                self.fell -= 1.0;
                self.flake(1.03);
            }
        }
        if BLOWS.get(self.blown).is_some_and(|at| t > *at) {
            self.blown += 1;
            self.blow(1.0, 0.55);
            for n in 0..self.pines.len() {
                let (foot, tall) = (self.pines[n].foot, self.pines[n].tall);
                if tall > 90.0 * self.k && self.rng.next() < 0.6 {
                    let y = foot + tall * self.rng.between(0.3, 0.8);
                    self.drop(n, 3, y, 30.0);
                }
            }
        }
        while let Some((_, who, what)) = CUES.get(self.told).filter(|cue| t > cue.0) {
            self.told += 1;
            if let Some(m) = self.men.iter_mut().find(|m| m.who == *who) {
                m.act(Some(*what));
            }
        }
    }

    /// Where a snowman looks with no cursor to follow, as yaw and pitch.
    fn gaze(&self, who: Who) -> [f64; 2] {
        let t = self.opening;
        if !(1.6..OPENING - 1.5).contains(&t) {
            return [Atlas::get().man(who).turn.to_degrees(), 0.0];
        }
        let (big, small) = match t {
            t if t < 4.6 => ([-34.0, 19.0], [-20.0, 20.0]),
            t if t < 7.2 => ([-44.0, 4.0], [-48.0, 9.0]),
            t if t < 10.4 => ([-52.0, -7.0], [42.0, 13.0]),
            t if t < 13.8 => ([-22.0, 10.0], [-30.0, 12.0]),
            _ => ([-50.0, -6.0], [38.0, 12.0]),
        };
        if who == Who::Big { big } else { small }
    }

    fn flake(&mut self, up: f64) {
        let r = &mut self.rng;
        let near = r.next().powf(1.8);
        let fast = (44.0 + near * 78.0 + r.between(0.0, 16.0)) * (self.h / 700.0).max(1.0);
        self.bits.push(Bit {
            x: r.between(-30.0, self.w + 30.0),
            y: self.h * up,
            vx: 0.0,
            // However late it is let go, it is down by the end.
            vy: -fast.max((self.h * up) / (OPENING - self.opening)),
            size: 2.2 + near * 5.0,
            a: 0.36 + near * 0.55,
            age: if up < 1.0 { 1.0 } else { 0.0 },
            life: 99.0,
            floor: if near > 0.25 {
                r.between(6.0, 64.0)
            } else {
                r.between(66.0, 104.0)
            } * self.k,
            kind: Kind::Flake,
            place: if near <= 0.25 { Where::Back } else { Where::Front },
            sway: r.between(0.0, 6.3),
            soft: false,
        });
    }

    /// The cursor going by or through a tree.
    fn brush(&mut self, n: usize, a: Point, b: Point, vx: f64) {
        let slide = self.slide(self.pines[n].foot);
        let (k, t) = (self.k, self.t);
        let p = &mut self.pines[n];
        let y = (a.y + b.y) / 2.0;
        let up = (y - p.foot) / p.tall;
        let half = p.tall * (0.04 + 0.36 * unit(1.0 - up).powf(0.86));
        let x = p.x + slide;
        let inside = up > -0.02 && up < 1.03 && a.x.min(b.x) < x + half && a.x.max(b.x) > x - half;
        if !inside {
            let near = (b.x - x).hypot((y - p.foot - p.tall).max(0.0)) / (170.0 * k);
            p.lean.v += clamp(vx * 0.011 * (-near * near).exp(), -9.0, 9.0);
            return;
        }
        p.lean.v += clamp(vx * 0.16, -95.0, 95.0) * (0.4 + 0.6 * unit(up));
        p.shiver = (p.shiver + 0.22).min(1.0);
        // Snow lies on it again after a while without anything having to run.
        p.load = unit(p.load + (t - p.shook) * 0.12);
        p.shook = t;
        let far = (b.x - a.x).hypot(b.y - a.y);
        let count = (p.load * 26.0).min(1.0 + (far / 9.0) * (p.tall / (130.0 * k)));
        if count < 0.5 {
            return;
        }
        p.load -= count / 26.0;
        self.drop(n, count.round() as usize, y, vx * 0.09);
    }

    /// Snow off a tree's boughs, about `y` up the page.
    fn drop(&mut self, n: usize, count: usize, y: f64, vx: f64) {
        let p = &self.pines[n];
        let slide = self.slide(p.foot);
        let k = self.k;
        let place = if p.y > Atlas::get().man(Who::Big).y {
            Where::Middle
        } else {
            Where::Front
        };
        let r = &mut self.rng;
        for _ in 0..count {
            let at = clamp(
                y + r.between(-0.16, 0.12) * p.tall,
                p.foot + p.tall * 0.12,
                p.foot + p.tall * 0.94,
            );
            let half = p.tall * 0.33 * (1.0 - (at - p.foot) / p.tall).powf(0.86);
            let clump = r.next() < 0.6;
            let size = if clump {
                r.between(3.2, 7.4)
            } else {
                r.between(1.6, 3.0)
            } * (0.55 + 0.45 * unit(p.tall / (170.0 * k)));
            self.bits.push(Bit {
                x: p.x + slide + r.between(-half, half),
                y: at,
                vx: vx * r.between(0.3, 1.0) + r.between(-16.0, 16.0),
                vy: r.between(-20.0, 24.0),
                size,
                a: if clump {
                    r.between(0.75, 1.0)
                } else {
                    r.between(0.4, 0.8)
                },
                age: 0.0,
                life: 9.0,
                floor: p.foot + r.between(-15.0, 5.0) * k,
                kind: if clump { Kind::Clump } else { Kind::Flake },
                place,
                sway: r.between(0.0, 6.0),
                soft: false,
            });
        }
    }

    fn sway(&mut self, dt: f64) -> bool {
        let mut busy = false;
        for p in &mut self.pines {
            // Tall ones are slow.
            let quick = 9.5 - 3.4 * unit(p.tall / (210.0 * self.k));
            p.lean.to = self.wind * 0.012;
            p.lean.step(dt, quick * quick, 2.3);
            p.shiver = (p.shiver - dt * 1.1).max(0.0);
            if p.lean.at.abs() < 0.06 && p.lean.v.abs() < 0.5 && p.shiver == 0.0 {
                (p.lean.at, p.lean.v) = (0.0, 0.0);
            } else {
                busy = true;
            }
        }
        busy
    }

    fn shine(&mut self, dt: f64) -> bool {
        self.pulses.retain_mut(|p| {
            p.t += dt;
            p.t < 2.2
        });
        let mut busy = !self.pulses.is_empty();
        let at = self.at;
        let t = self.opening;
        let opens = t < OPENING;
        let lively = if at.is_some() { (-self.idle * 2.2).exp() } else { 0.0 };
        let mut pines = std::mem::take(&mut self.pines);
        for p in pines.iter_mut().filter(|p| !p.lamps.is_empty()) {
            let slide = self.slide(p.foot);
            // Within reach, the lights answer in rings from under the cursor.
            if let Some(at) = at
                && self.idle == 0.0
                && (at.x - p.x - slide).abs() < p.tall * 0.42
                && at.y > p.foot
                && at.y < p.foot + p.tall * 1.1
                && !self.pulses.iter().any(|q| q.speed < 500.0 && q.t < 0.32)
            {
                self.pulses.push(Pulse {
                    x: at.x,
                    y: at.y,
                    t: 0.0,
                    strong: 1.5,
                    speed: 210.0,
                });
            }
            for l in &mut p.lamps {
                let lit = !opens || t > l.from;
                let mut to = if lit { 1.0 } else { 0.0 };
                if opens && lit {
                    to += 0.34
                        * (t * (1.4 + (l.phase % 1.7)) + l.phase).sin()
                        * unit((OPENING - t) / 3.0)
                        * unit((t - l.from - 0.6) / 2.0);
                    // Each comes on with a flash, the star's the longest.
                    let (strong, quick) = if l.c == STAR { (1.4, 1.6) } else { (1.0, 3.6) };
                    to += strong * (-(t - l.from) * quick).exp();
                }
                let (x, y) = (l.x + slide, l.y);
                if let (true, Some(at)) = (lit, at) {
                    let (dx, dy) = ((at.x - x) / 105.0, (at.y - y).max(0.0) / 330.0);
                    to += 1.15 * (-dx * dx - dy * dy).exp() * lively;
                }
                if lit {
                    for q in &self.pulses {
                        let d = (x - q.x).hypot(y - q.y) - q.speed * q.t;
                        let wide = if q.speed < 500.0 { 22.0 } else { 70.0 };
                        to += q.strong * (-(d * d) / (2.0 * wide * wide)).exp() * (-q.t * 1.1).exp();
                    }
                }
                l.bright += (to - l.bright) * (dt * 16.0).min(1.0);
                if (to - l.bright).abs() > 0.012 {
                    busy = true;
                } else {
                    l.bright = to;
                }
            }
        }
        self.pines = pines;
        busy || lively > 0.02
    }

    fn live(&mut self, dt: f64) -> bool {
        let mut any = false;
        let atlas = Atlas::get();
        for n in 0..self.men.len() {
            let a = atlas.man(self.men[n].who);
            let [mut yaw, mut pitch] = self.gaze(self.men[n].who);
            let mid = self.men[n].x + self.slide(self.men[n].y);
            let m = &mut self.men[n];
            if let Some(at) = self.at {
                if self.idle < 4.0 {
                    yaw = (at.x - mid).atan2(210.0).to_degrees();
                    pitch = (at.y - a.head[1] * self.k).atan2(330.0).to_degrees();
                } else {
                    // It keeps looking where the cursor stopped.
                    (yaw, pitch) = (m.yaw.to, m.pitch.to);
                }
            }
            m.yaw.to = clamp(yaw, atlas.yaw[0], atlas.yaw[atlas.yaw.len() - 1]);
            m.pitch.to = clamp(pitch, atlas.pitch[0], atlas.pitch[atlas.pitch.len() - 1]);
            m.yaw.step(dt, 60.0, 13.0);
            m.pitch.step(dt, 60.0, 13.0);
            m.lean.to = self.wind * 0.004;
            m.lean.step(dt, 90.0, 5.0);
            // As React has it, the pitch is not looked at while the yaw moves.
            let mut busy = !m.yaw.still(0.12) || !m.pitch.still(0.12);
            if m.lean.at.abs() < 0.04 && m.lean.v.abs() < 0.4 {
                (m.lean.at, m.lean.v) = (0.0, 0.0);
            } else {
                busy = true;
            }
            if let Some(act) = &mut m.act {
                act.t += dt / if act.what == What::Tip { 2.1 } else { 1.9 };
                if act.t >= 1.0 {
                    m.act = None;
                }
                busy = true;
            }
            // It blinks only while something else is moving: that alone wakes nothing.
            m.blink_in -= dt;
            if m.blink_in < -0.17 {
                m.blink_in = self.rng.between(1.6, 4.4);
            }
            m.shut = if m.blink_in < 0.0 {
                swell(-m.blink_in / 0.17, 0.25)
            } else {
                0.0
            };
            any |= busy || m.shut > 0.0;
        }
        any
    }

    fn fall(&mut self, dt: f64) -> bool {
        let mut puffs = Vec::new();
        let (wind, r) = (self.wind, &mut self.rng);
        self.bits.retain_mut(|b| {
            b.age += dt;
            match b.kind {
                Kind::Puff => {
                    b.x += b.vx * dt;
                    b.y += b.vy * dt;
                    b.size += 13.0 * dt;
                    return b.age < b.life;
                }
                Kind::Clump => {
                    b.vy = (b.vy - 460.0 * dt).max(-330.0);
                    b.vx *= (-dt * 1.2).exp();
                }
                Kind::Flake if b.life < 90.0 => {
                    b.vy += (if b.soft { -30.0 } else { -64.0 } - b.vy) * (dt * 2.2).min(1.0);
                    if b.soft {
                        b.size += 14.0 * dt;
                    }
                    b.vx *= (-dt * 1.6).exp();
                }
                Kind::Flake => {}
            }
            let (blown, drifts) = match b.kind {
                Kind::Clump => (0.1, 0.0),
                _ => (0.6, (b.age * 1.3 + b.sway).cos() * 9.0),
            };
            b.x += (b.vx + blown * wind + drifts) * dt;
            b.y += b.vy * dt;
            if b.y > b.floor {
                return b.age < b.life;
            }
            let lies = Bit {
                y: b.floor,
                age: 0.0,
                kind: Kind::Puff,
                ..*b
            };
            if b.kind == Kind::Clump && b.size > 3.4 {
                for _ in 0..3 {
                    puffs.push(Bit {
                        vx: r.between(-26.0, 26.0),
                        vy: r.between(3.0, 18.0),
                        size: r.between(3.0, 6.0),
                        a: 0.34,
                        life: r.between(0.35, 0.7),
                        ..lies
                    });
                }
            }
            // It lies a moment, and is part of the rest.
            puffs.push(Bit {
                vx: 0.0,
                vy: 0.0,
                size: b.size * 0.9,
                a: b.a * 0.7,
                life: 0.55,
                ..lies
            });
            false
        });
        self.bits.append(&mut puffs);
        if self.bits.len() > 640 {
            self.bits.drain(..self.bits.len() - 640);
        }
        !self.bits.is_empty()
    }

    /// The cursor leaves a furrow where it goes over the ground.
    fn tread(&mut self, a: Point, b: Point) {
        if a.y.min(b.y) > FAR_UP * self.k {
            return;
        }
        let far = (b.x - a.x).hypot(b.y - a.y);
        let n = (far / 3.0).ceil().max(1.0) as usize;
        for i in 1..=n {
            let u = i as f64 / n as f64;
            let y = a.y + (b.y - a.y) * u;
            let x = a.x + (b.x - a.x) * u - self.slide(y);
            if y < 0.0 || y > self.crest(x) - 3.0 {
                continue;
            }
            // Further up the page is further off, and flatter to the eye.
            let near = 1.0 - 0.5 * unit(y / (FAR_UP * self.k));
            let (rx, ry) = (13.0 * near, 7.5 * near);
            let from = |v: f64| (v / CELL).floor().max(0.0) as usize;
            let to =
                |v: f64, most: usize| ((v / CELL).ceil().max(-1.0) as isize + 1).min(most as isize).max(0) as usize;
            for j in from(y - ry)..to(y + ry, self.rows) {
                for c in from(x - rx)..to(x + rx, self.cols) {
                    let d = (((c as f64 + 0.5) * CELL - x) / rx).hypot(((j as f64 + 0.5) * CELL - y) / ry);
                    if d >= 1.0 {
                        continue;
                    }
                    let deep = &mut self.trod[j * self.cols + c];
                    *deep = deep.max((1.0 - d * d).powf(0.8) as f32);
                    let s = self.treads.unwrap_or([c, j, c, j]);
                    self.treads = Some([s[0].min(c), s[1].min(j), s[2].max(c), s[3].max(j)]);
                }
            }
            if self.rng.next() < 0.16 {
                let slide = self.slide(y);
                let r = &mut self.rng;
                self.bits.push(Bit {
                    x: x + slide + r.between(-6.0, 6.0),
                    y: y + 2.0,
                    vx: (b.x - a.x) * 1.6 + r.between(-22.0, 22.0),
                    vy: r.between(24.0, 74.0),
                    size: r.between(1.6, 3.8),
                    a: 0.85,
                    age: 0.0,
                    life: 2.0,
                    floor: y - r.between(0.0, 4.0),
                    kind: Kind::Clump,
                    place: Where::Front,
                    sway: 0.0,
                    soft: false,
                });
            }
        }
    }

    fn fill(&mut self, dt: f64) -> bool {
        let Some(s) = self.treads else { return false };
        let mut left = false;
        for j in s[1]..=s[3] {
            for i in s[0]..=s[2] {
                let at = j * self.cols + i;
                if self.trod[at] <= 0.0 {
                    continue;
                }
                self.trod[at] = (self.trod[at] - (dt / FILLS) as f32).max(0.0);
                self.bytes[at] = (self.trod[at] * 255.0) as u8;
                left |= self.trod[at] > 0.0;
            }
        }
        if !left {
            self.treads = None;
        }
        left
    }

    /// Whether any snow is trodden.
    pub fn trodden(&self) -> bool {
        self.treads.is_some()
    }

    /// Points to a point of the scene.
    pub fn scale(&self) -> f64 {
        self.k
    }

    pub fn lean(&self) -> Lean {
        let high = FAR_UP * self.k;
        Lean {
            front: self.slide(0.0),
            back: self.slide(high),
            high,
        }
    }

    /// Where the halves meet, and how softly.
    pub fn seam(&self) -> [f64; 2] {
        [self.seam, (self.w / 40.0).min(24.0)]
    }

    /// Lists what is where, back to front.
    pub fn draw(&self) -> Vec<Item> {
        let mut out = Vec::new();
        if self.w == 0.0 {
            return out;
        }
        self.snow(&mut out, Where::Back);
        for right in [false, true] {
            let cut = Atlas::get().cut(if right { "ground.right" } else { "ground.left" });
            out.push(Item::Ground {
                cut,
                rect: self.rect(cut, !right),
                right,
            });
        }
        for p in &self.pines {
            self.draw_pine(&mut out, p);
        }
        // The snowmen stand before every tree but the little lit one across the page.
        self.snow(&mut out, Where::Middle);
        for m in &self.men {
            self.draw_man(&mut out, m);
        }
        self.glow(&mut out);
        self.snow(&mut out, Where::Front);
        out
    }

    fn snow(&self, out: &mut Vec<Item>, place: Where) {
        let c = if self.night {
            [0.925, 0.953, 1.0]
        } else {
            [0.62, 0.71, 0.83]
        };
        let dots = self.bits.iter().filter(|b| b.place == place).filter_map(|b| {
            let gone = match b.kind {
                Kind::Puff => 1.0 - b.age / b.life,
                _ if b.life < 90.0 => unit((b.life - b.age) / if b.soft { b.life * 0.8 } else { 0.6 }),
                _ => 1.0,
            };
            let a = b.a * gone * unit(b.age * 6.0);
            let glows = if b.soft { Glows::Haze } else { Glows::Snow };
            (a > 0.0).then_some(Item::Dot(Dot {
                x: b.x,
                y: b.y,
                size: b.size,
                a,
                c,
                glows,
            }))
        });
        out.extend(dots.take(DOTS));
    }

    fn rect(&self, cut: Cut, left: bool) -> Rect {
        let s = self.k / Atlas::get().px;
        Rect {
            x: self.pin_to(cut.x, left),
            y: cut.y * self.k,
            w: cut.w * s,
            h: cut.h * s,
        }
    }

    fn draw_pine(&self, out: &mut Vec<Item>, p: &Pine) {
        let cut = Atlas::get().cut(&format!("pine{}", p.i));
        let pose = Pose {
            push: [self.slide(p.foot), 0.0],
            bend: [p.foot, p.tall, p.lean.at, 1.55],
            wag: [p.shiver * 2.1 * self.k, self.t * 31.0 + p.i as f64, 15.0],
            spin: [0.0; 3],
        };
        let lit = (!p.lamps.is_empty()).then(|| Lit {
            off: Atlas::get().cut(&format!("off{}", p.i)),
            lamps: p.lamps.iter().map(|l| [l.x, l.y, l.bright]).collect(),
        });
        out.push(Item::Part {
            cut,
            rect: self.rect(cut, p.left),
            pose,
            lit,
        });
    }

    fn draw_man(&self, out: &mut Vec<Item>, m: &Man) {
        let atlas = Atlas::get();
        let a = atlas.man(m.who);
        let k = self.k;
        let at = |p: [f64; 2]| [self.pin_to(p[0], false), p[1] * k];
        let slide = self.slide(m.y);
        let tall = (a.head[1] - a.foot[1]) * k;
        let (up, leans) = match m.act {
            Some(Act { what: What::Tip, t }) => (swell(t, 0.34), -2.6),
            Some(Act { what: What::Wave, t }) => (swell(t, 0.5), 1.6),
            None => (0.0, 0.0),
        };
        let bend = [m.y, tall, m.lean.at + leans * up * k, 1.0];
        let part = |out: &mut Vec<Item>, name: &str, push: [f64; 2], spin: [f64; 3]| {
            let cut = atlas.cut(&format!("{}.{name}", m.who.name()));
            let pose = Pose {
                push: [slide + push[0], push[1]],
                bend,
                spin,
                wag: [0.0; 3],
            };
            out.push(Item::Part {
                cut,
                rect: self.rect(cut, false),
                pose,
                lit: None,
            });
        };
        // Its arm goes up to the hat, or up and to and fro.
        let (mut wave, mut tip) = (0.0, 0.0);
        match m.act {
            Some(Act { what: What::Wave, t }) => wave = up * (0.72 + 0.3 * (t * 25.0).sin()),
            Some(Act { what: What::Tip, .. }) => tip = up,
            None => {}
        }
        let [lx, ly] = at(a.shoulder_l);
        let [rx, ry] = at(a.shoulder_r);
        part(out, "armL", [0.0; 2], [lx, ly, -(wave * 0.95 + tip * 0.98)]);
        part(out, "armR", [0.0; 2], [rx, ry, wave * 0.1]);
        part(out, "body", [0.0; 2], [0.0; 3]);
        self.draw_face(out, m, bend, slide, at(a.head));
        part(out, "scarf", [0.0; 2], [0.0; 3]);
        if m.who != Who::Big {
            return;
        }
        let [hx, hy] = at(a.head);
        let r = a.r[2] * k;
        // The hat goes back a little as it looks up, and over as it looks round.
        let nod = m.pitch.at / 20.0;
        let shift = ((m.yaw.at - a.turn.to_degrees()) / 50.0) * r * 0.07;
        part(
            out,
            "hat",
            [shift - tip * r * 0.3, tip * r * 0.72 - nod * r * 0.07],
            [hx - r * 0.7, hy + r * 0.5, tip * 0.42 - shift * 0.006],
        );
    }

    fn draw_face(&self, out: &mut Vec<Item>, m: &Man, bend: [f64; 4], slide: f64, mid: [f64; 2]) {
        let atlas = Atlas::get();
        let span = |list: &[f64], v: f64| {
            let mut i = 0;
            while i < list.len() - 2 && v > list[i + 1] {
                i += 1;
            }
            let f = unit((v - list[i]) / (list[i + 1] - list[i]));
            // Mostly one picture or the other, and briefly both.
            (i, ease(unit((f - 0.3) / 0.4)))
        };
        let (yi, yf) = span(&atlas.yaw, m.yaw.at);
        let (pi, pf) = span(&atlas.pitch, m.pitch.at);
        const NEAR: [(usize, usize); 4] = [(0, 0), (1, 0), (0, 1), (1, 1)];
        let cuts = NEAR.map(|(dy, dp)| atlas.cut(&format!("{}.head.{}.{}", m.who.name(), yi + dy, pi + dp)));
        let turns = NEAR.map(|(dy, dp)| {
            let much = if dy == 1 { yf } else { 1.0 - yf } * if dp == 1 { pf } else { 1.0 - pf };
            [
                much,
                (m.yaw.at - atlas.yaw[yi + dy]).to_radians(),
                (m.pitch.at - atlas.pitch[pi + dp]).to_radians(),
            ]
        });
        let a = atlas.man(m.who);
        let r = a.r[2];
        // Where the eyes are now: turned about the upright, tipped, and seen from
        // the camera's own height.
        let (turn, tip, down) = (
            m.yaw.at.to_radians() - a.turn,
            m.pitch.at.to_radians(),
            11.0 * PI / 180.0,
        );
        let eyes = a.eyes.map(|[ex, ey, ez]| {
            let x = ex * turn.cos() - ey * turn.sin();
            let fwd = -(ex * turn.sin() + ey * turn.cos());
            let high = ez * tip.cos() + fwd * tip.sin();
            let out = fwd * tip.cos() - ez * tip.sin();
            [x / r, (high * down.cos() - out * down.sin()) / r]
        });
        out.push(Item::Head {
            rect: self.rect(cuts[0], false),
            pose: Pose {
                push: [slide, 0.0],
                bend,
                ..Pose::default()
            },
            head: Head {
                cuts,
                turns,
                mid,
                r: r * self.k,
                shut: m.shut,
                eyes,
            },
        });
    }

    /// The haze of light about each lamp.
    fn glow(&self, out: &mut Vec<Item>) {
        for p in &self.pines {
            let slide = self.slide(p.foot);
            for l in &p.lamps {
                let h = ((l.y - p.foot) / p.tall).max(0.0);
                let star = l.c == STAR;
                let (wide, strong, day) = if star { (96.0, 0.36, 0.28) } else { (24.0, 0.42, 0.6) };
                let a = unit(strong * l.bright) * if self.night { 1.0 } else { day };
                if a > 0.0 {
                    out.push(Item::Dot(Dot {
                        x: l.x + slide + p.lean.at * h.powf(1.55),
                        y: l.y,
                        size: wide * self.k * (0.7 + 0.42 * l.bright.min(2.4)),
                        a,
                        c: LAMP[l.c],
                        glows: Glows::Light,
                    }));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f64 = 1032.0;
    const H: f64 = 756.0;
    const TICK: f64 = 1.0 / 60.0;

    fn open(w: f64, h: f64, seed: u64) -> World {
        let mut world = World::new(Rng::new(seed));
        world.resize(w, h);
        world
    }

    /// Runs `seconds`, or until it rests, and says how long that took.
    fn run(world: &mut World, seconds: f64) -> f64 {
        let mut t = 0.0;
        while t < seconds {
            world.step(TICK);
            if !world.awake {
                return t;
            }
            t += TICK;
        }
        seconds
    }

    /// Runs `seconds` whole, with the cursor going where `at` says.
    fn drag(world: &mut World, seconds: f64, at: impl Fn(f64) -> Point) {
        let mut t = 0.0;
        while t < seconds {
            world.point(Some(at(t)));
            world.step(TICK);
            t += TICK;
        }
    }

    #[test]
    fn the_opening_ends_and_then_nothing_moves() {
        for (seed, (w, h)) in [(560.0, 500.0), (W, H), (2200.0, 1300.0)].into_iter().enumerate() {
            let mut world = open(w, h, seed as u64);
            let rested = run(&mut world, OPENING + 8.0);
            assert!(rested > OPENING - 1.0 && rested < OPENING + 3.0, "{rested} at {w}");
        }
    }

    #[test]
    fn a_cursor_going_from_the_sidebar_to_the_composer_sets_it_off_and_it_rests_again() {
        let mut world = open(W, H, 1);
        run(&mut world, OPENING + 8.0);
        world.point(Some(Point { x: 0.0, y: 560.0 }));
        run(&mut world, 0.1);
        assert!(world.awake);
        assert!(world.men.iter().any(|m| m.act.is_some()));
        drag(&mut world, 1.0, |t| Point { x: 460.0 * t, y: 560.0 });
        assert!(run(&mut world, 12.0) < 6.0);
    }

    #[test]
    fn passing_over_a_snowman_is_enough_for_it_to_answer() {
        let mut world = open(W, H, 2);
        run(&mut world, OPENING + 8.0);
        world.point(Some(Point { x: 300.0, y: 600.0 }));
        run(&mut world, 10.0);
        for n in 0..2 {
            assert_eq!(world.men[n].act, None);
            let x = world.men[n].x;
            drag(&mut world, 0.4, |t| Point {
                x: x - 60.0 + 200.0 * t,
                y: 80.0,
            });
            assert!(world.men[n].act.is_some());
            run(&mut world, 10.0);
        }
    }

    #[test]
    fn its_powder_and_furrow_are_gone_a_while_after_the_cursor() {
        let mut world = open(W, H, 3);
        run(&mut world, OPENING + 8.0);
        drag(&mut world, 1.0, |t| Point {
            x: 200.0 + 500.0 * t,
            y: 30.0,
        });
        assert!(world.trodden() && !world.bits.is_empty());
        world.point(None);
        run(&mut world, 12.0);
        assert!(!world.trodden() && world.bits.is_empty());
        assert!(world.bytes.iter().all(|b| *b == 0));
    }
}
