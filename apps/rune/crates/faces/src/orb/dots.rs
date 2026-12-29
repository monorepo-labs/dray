//! Where an orb's dots are at a time: `@yogesharc/thinking-orbs` 0.1.2 (MIT,
//! see THIRD-PARTY-LICENSES.md), for the looks Dray draws.

use std::f64::consts::{PI, TAU};

use super::OrbState;

type P3 = [f64; 3];

/// One dot, in points: where it is, its radius and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub a: f64,
}

fn ease(x: f64) -> f64 {
    (1.0 - (PI * x).cos()) / 2.0
}

fn hash(n: f64) -> f64 {
    let s = (n * 127.1).sin() * 43758.5453;
    s - s.floor()
}

fn dist2(a: P3, b: P3) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

fn length(v: P3) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn unit(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

/// The `k` points nearest `pts[i]`, nearest first, the earlier of two as near.
fn nearest(pts: &[P3], i: usize, k: usize) -> Vec<usize> {
    let mut by: Vec<(f64, usize)> = (0..pts.len())
        .filter(|&j| j != i)
        .map(|j| (dist2(pts[i], pts[j]), j))
        .collect();
    by.sort_by(|a, b| a.0.total_cmp(&b.0));
    by.truncate(k);
    by.into_iter().map(|(_, j)| j).collect()
}

/// A spring from 0 to 1: about 22% past, 5% under, then 1 exactly at `x` = 1.
fn spring(x: f64) -> f64 {
    1.0 - (-4.5 * x).exp() * (3.0 * PI * x).cos() - x * (-4.5f64).exp()
}

/// Retrying's spin at `t`, `w` radians a millisecond, every 3.2s: turns 2s, brakes,
/// springs back 60% of what it turned, then speeds up again.
fn rewind(t: f64, w: f64) -> f64 {
    let k = (t / 3200.0).floor();
    let u = t - k * 3200.0;
    let back = 0.6 * 2100.0 * w;
    // Braking and speeding up are linear over 200ms, so each covers 100ms' worth.
    let forward = 2200.0 * w;
    let turned = if u < 2000.0 {
        u * w
    } else if u < 2200.0 {
        let x = (u - 2000.0) / 200.0;
        (2000.0 + 200.0 * (x - x * x / 2.0)) * w
    } else if u < 3000.0 {
        2100.0 * w - back * spring((u - 2200.0) / 800.0)
    } else {
        let x = (u - 3000.0) / 200.0;
        2100.0 * w - back + 100.0 * x * x * w
    };
    k * (forward - back) + turned
}

/// One full turn, in milliseconds.
fn period(state: OrbState) -> f64 {
    match state {
        OrbState::Working | OrbState::Gyro => 3000.0,
        OrbState::Reasoning => 6500.0,
        OrbState::Compacting => 10000.0,
        _ => 13000.0,
    }
}

fn yaw_of(state: OrbState, t: f64) -> f64 {
    match state {
        OrbState::Retrying => rewind(2.0 * t, TAU / 9000.0),
        // It only blinks, so between blinks there is nothing to draw.
        OrbState::Blink => 0.0,
        _ => t / period(state) * TAU,
    }
}

const LENS_MS: f64 = 1800.0;
/// The lens's angular radius: a bit under half the sphere's width across.
const LENS: f64 = 0.6;

/// The `k`th spot searching looks at, 15 to 45 degrees off centre.
fn spot(k: f64) -> P3 {
    let phi = k * 2.45 + hash(k) * 1.5;
    let theta = (15.0 + 30.0 * hash(k + 0.5)).to_radians();
    [theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()]
}

fn lens_at(t: f64) -> P3 {
    let k = (t / LENS_MS).floor();
    let u = t / LENS_MS - k;
    // It glides for the first part of a hop, then lingers.
    let e = if u < 0.4 { ease(u / 0.4) } else { 1.0 };
    let (a, b) = (spot(k), spot(k + 1.0));
    let v: P3 = std::array::from_fn(|j| a[j] + (b[j] - a[j]) * e);
    let n = length(v);
    v.map(|x| x / n)
}

/// Blink's beat, and how much of it the blink itself takes.
const BEAT: f64 = 2600.0;
const BLINK: f64 = 430.0;

/// How far from the middle the lids are.
fn lids_at(t: f64) -> f64 {
    let u = t % BEAT;
    if u < 120.0 {
        1.2 * (1.0 - ease(u / 120.0))
    } else if u < 180.0 {
        0.0
    } else if u < BLINK {
        1.2 * ease((u - 180.0) / 250.0)
    } else {
        1.2
    }
}

/// When a still look next moves, or none while it is moving.
pub(super) fn next_move(state: OrbState, t: f64) -> Option<f64> {
    (state == OrbState::Blink && t % BEAT >= BLINK).then(|| ((t / BEAT).floor() + 1.0) * BEAT)
}

/// Background's eight arms, wound pole to pole. Toward the poles every other arm
/// stops, then every other of those, so the caps fill without clotting.
fn arms(count: f64) -> Vec<P3> {
    let g = (4.0 * PI / count).sqrt();
    let along = 0.6 * g;
    let mut out = Vec::new();
    for m in 0..8i32 {
        let room = if m == 0 { 8 } else { m.isolate_lowest_one() } as f64;
        let limit = 85f64.to_radians().min((g * 8.0 / (TAU * room)).min(1.0).acos());
        let mut lat = -limit + (m as f64 * 0.618) % 1.0 * along;
        while lat <= limit {
            let lon = m as f64 / 8.0 * TAU - lat;
            out.push([lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin()]);
            lat += along / (1.0 + lat.cos().powi(2)).sqrt();
        }
    }
    out
}

/// A Fibonacci spiral over the unit sphere.
fn sphere(count: usize) -> Vec<P3> {
    let golden = PI * (3.0 - 5f64.sqrt());
    (0..count)
        .map(|i| {
            let y = 1.0 - 2.0 * (i as f64 + 0.5) / count as f64;
            let r = (1.0 - y * y).sqrt();
            let th = i as f64 * golden;
            [r * th.cos(), y, r * th.sin()]
        })
        .collect()
}

/// Reasoning's walk: a hop every `HOP` ms to one of the `REACH` nearest dots, the
/// last `TAIL` lit and fading, `WALK` of them kept.
const HOP: f64 = 220.0;
const TAIL: usize = 5;
const REACH: usize = 24;
const WALK: usize = 16;

/// The frame's turn: yaw's and pitch's sines and cosines.
#[derive(Clone, Copy)]
struct Turn {
    sy: f64,
    cy: f64,
    st: f64,
    ct: f64,
}

impl Turn {
    /// How far a dot faces you.
    fn facing(self, p: P3) -> f64 {
        p[1] * self.st + (-p[0] * self.sy + p[2] * self.cy) * self.ct
    }
}

/// One orb's dots, and for reasoning the walk over them so far.
pub struct Dots {
    state: OrbState,
    size: f64,
    points: Vec<P3>,
    near: Vec<Vec<usize>>,
    walk: Vec<usize>,
    hops: f64,
    lit: Vec<f64>,
}

impl Dots {
    /// The dots of one look at one size.
    pub fn new(state: OrbState, size: f64) -> Dots {
        let count = (size * 4.0).round().max(8.0);
        let points = match state {
            OrbState::Background => arms(count),
            _ => sphere(count as usize),
        };
        let near = match state {
            OrbState::Reasoning => (0..points.len()).map(|i| nearest(&points, i, REACH)).collect(),
            _ => Vec::new(),
        };
        Dots {
            state,
            size,
            near,
            walk: Vec::new(),
            hops: 0.0,
            lit: vec![0.0; points.len()],
            points,
        }
    }

    fn reason(&mut self, t: f64, turn: Turn) {
        let s = t / HOP;
        let n = s.floor();
        let f = s - n;
        if self.walk.is_empty() {
            let facing = |k: usize| turn.facing(self.points[k]);
            let first = (0..self.points.len()).fold(0, |b, k| if facing(k) > facing(b) { k } else { b });
            self.walk.push(first);
        }
        self.hops = self.hops.max(n - WALK as f64);
        while self.hops < n {
            let next = &self.near[*self.walk.last().unwrap_or(&0)];
            let recent = &self.walk[self.walk.len().saturating_sub(8)..];
            // The neighbour facing you most, with a little chance so it wanders, and
            // never back onto the last eight.
            let mut best = (f64::NEG_INFINITY, next[0]);
            for (j, &k) in next.iter().enumerate() {
                let score = turn.facing(self.points[k]) + 0.35 * hash(self.hops * 31.0 + j as f64);
                if !recent.contains(&k) && score > best.0 {
                    best = (score, k);
                }
            }
            self.walk.push(best.1);
            if self.walk.len() > WALK {
                self.walk.remove(0);
            }
            self.hops += 1.0;
        }
        self.lit.fill(0.0);
        for (j, &k) in self.walk.iter().rev().take(TAIL).enumerate().rev() {
            let light = match j {
                0 => ease((f * 2.0).min(1.0)),
                _ => 1.0 - (j as f64 - 1.0 + f) / TAIL as f64,
            };
            self.lit[k] = self.lit[k].max(light);
        }
    }

    /// Every dot at `t` milliseconds on the look's clock.
    pub fn at(&mut self, t: f64, mut dot: impl FnMut(Dot)) {
        let state = self.state;
        let size = self.size;
        let centre = size / 2.0;
        let radius = centre * 0.8;
        let rest = (size / 64.0).powf(0.6) * 0.72;
        let yaw = yaw_of(state, t);
        // Gyro's axis circles every 5s, tipping 10 degrees and leaning 12.
        let gyro = (state == OrbState::Gyro).then(|| t / 5000.0 * TAU);
        let pitch = (20.0 + gyro.map_or(0.0, |g| 10.0 * g.cos())).to_radians();
        let roll = gyro.map_or(0.0, |g| (12.0 * g.sin()).to_radians());
        let turn = Turn {
            sy: yaw.sin(),
            cy: yaw.cos(),
            st: pitch.sin(),
            ct: pitch.cos(),
        };
        if state == OrbState::Reasoning {
            self.reason(t, turn);
        }
        let Turn { sy, cy, st, ct } = turn;
        // Gyro's ends turn against its middle, back and forth.
        let twist = if gyro.is_some() {
            0.5 * (t / 2600.0 * TAU).sin()
        } else {
            0.0
        };
        let lens = (state == OrbState::Searching).then(|| lens_at(t));
        let lids = (state == OrbState::Blink).then(|| lids_at(t));
        let sweep = (state == OrbState::Compacting).then(|| sweep_at(t));
        let comet = (state == OrbState::Waiting).then(|| Comet::at(t, yaw));

        for (i, &[x, y, z]) in self.points.iter().enumerate() {
            let (ly, lc) = match twist {
                0.0 => (sy, cy),
                tw => (yaw + 1.4 * tw * y).sin_cos(),
            };
            let z1 = -x * ly + z * lc;
            let mut vx = x * lc + z * ly;
            let mut vy = y * ct - z1 * st;
            let vz = y * st + z1 * ct;
            let d = (vz + 1.0) / 2.0;
            let mut r = (0.5 + 1.4 * d) * rest;
            // From 0 just behind the rim to 1 at the front, so the back fades.
            let mut a = ((d - 0.3) / 0.7).max(0.0);

            if let Some(lens) = lens {
                let cos = (vx * lens[0] + vy * lens[1] + vz * lens[2]) / length([vx, vy, vz]);
                let angle = cos.min(1.0).acos();
                let w = if angle < LENS {
                    (1.0 - (angle / LENS).powi(2)).powi(2)
                } else {
                    0.0
                };
                a *= 1.0 - 0.55 * (1.0 - w);
                if size <= 24.0 {
                    r *= 1.0 + 0.5 * w;
                }
                if w > 0.0 {
                    vx *= 1.0 + 0.12 * w;
                    vy *= 1.0 + 0.12 * w;
                    vx += (vx - lens[0]) * 0.35 * w;
                    vy += (vy - lens[1]) * 0.35 * w;
                    r *= 1.0 + 0.9 * w;
                    a += (1.0 - a) * w;
                }
            }
            if let Some((at, hold)) = sweep {
                let w = unit((at - vx) / 0.2) * hold;
                vx *= 1.0 - 0.3 * w;
                vy *= 1.0 - 0.3 * w;
                r *= 1.0 - 0.45 * w;
            }
            match state {
                OrbState::Working => {
                    // A ring of light runs down, and what it passed pulls in, then lets go.
                    let u = t % 1700.0;
                    let at = 1.3 - 2.6 * ease((u / 1200.0).min(1.0));
                    let (tip, lean) = (30f64.to_radians(), 10f64.to_radians());
                    let q = -vx * lean.sin() * tip.cos() + vy * lean.cos() * tip.cos() + vz * tip.sin();
                    let g = if u < 1200.0 {
                        (-((q - at) / 0.2).powi(2)).exp()
                    } else {
                        0.0
                    };
                    r *= 1.0 + 0.6 * g;
                    a += (1.0 - a) * g;
                    let held = if u < 1200.0 {
                        1.0
                    } else {
                        1.0 - (1.6 * (u - 1200.0) / 800.0).min(1.0)
                    };
                    let w = unit((q - at) / 0.2) * held;
                    vx *= 1.0 - 0.08 * w;
                    vy *= 1.0 - 0.08 * w;
                    r *= 1.0 - 0.15 * w;
                }
                OrbState::Lighthouse => {
                    // A beam leaning 30 degrees, a lap every 2.5s, its trail 90 degrees behind.
                    a *= 0.5;
                    let (ls, lc) = 30f64.to_radians().sin_cos();
                    let across = vx * lc - vy * ls;
                    let toward = -st * (vx * ls + vy * lc) + ct * vz;
                    let off = across.atan2(toward) - ((t / 2500.0) % 1.0 * TAU - PI);
                    let dphi = (off + PI).rem_euclid(TAU) - PI;
                    let beam = if dphi < 0.0 {
                        (1.0 + dphi / (PI / 2.0)).max(0.0)
                    } else {
                        (-(dphi / 0.45).powi(2)).exp()
                    };
                    let g = beam * (0.25 + 0.75 * unit((d - 0.4) / 0.3));
                    r *= 1.0 + 0.6 * g;
                    a += (1.0 - a) * g;
                }
                OrbState::Reasoning => {
                    let spark = self.lit[i];
                    a *= 0.5;
                    r *= 1.0 + 0.8 * spark;
                    a += (1.0 - a) * spark;
                }
                _ => {}
            }
            if let Some(comet) = &comet {
                let w = comet.light([x, y, z], t);
                a = a * 0.5 + (1.0 - a * 0.5) * w;
                r *= 1.0 + 1.1 * w;
            }
            if let Some(lids) = lids {
                let edge = if lids < 1.2 {
                    (-((vy.abs() - lids) / 0.06).powi(2)).exp()
                } else {
                    0.0
                };
                a *= unit((lids - vy.abs()) / 0.08);
                r *= 1.0 + 0.4 * edge;
                a += (1.0 - a) * edge * unit((d - 0.4) / 0.3);
            }
            if roll != 0.0 {
                let (sr, cr) = roll.sin_cos();
                (vx, vy) = (vx * cr - vy * sr, vx * sr + vy * cr);
            }
            dot(Dot {
                x: centre + vx * radius,
                y: centre - vy * radius,
                r,
                a,
            });
        }
    }
}

/// Compacting's line, crossing over 2s, and how far what it passed is packed: held,
/// then let go past loose and back.
fn sweep_at(t: f64) -> (f64, f64) {
    let u = (t % 2800.0) / 2800.0;
    let s = (u - 0.7) / 0.3;
    let hold = if u < 0.7 {
        1.0
    } else if s < 0.45 {
        1.0 - 1.25 * ease(s / 0.45)
    } else if s < 0.7 {
        -0.25 * (1.0 - (s - 0.45) / 0.25).powi(2)
    } else {
        0.0
    };
    (-1.15 + 2.3 * (u / 0.7).min(1.0), hold)
}

/// Waiting's comet: a lap every 2s, from 70 degrees north to 70 south every 6s.
struct Comet {
    head: f64,
    /// How fast it moves over the sphere's own surface, in radians a millisecond.
    ahead: f64,
    /// It fades at each end of a descent, so the jump back to the top doesn't show.
    glow: f64,
}

impl Comet {
    fn at(t: f64, yaw: f64) -> Comet {
        Comet {
            head: t / 2000.0 * TAU + yaw,
            ahead: TAU / 2000.0 + TAU / period(OrbState::Waiting),
            glow: (3.0 * (PI * ((t % 6000.0) / 6000.0)).sin()).min(1.0),
        }
    }

    fn light(&self, [x, y, z]: P3, t: f64) -> f64 {
        let lat = (y / length([x, y, z])).asin();
        let lon = z.atan2(x);
        let off = (lon - self.head).sin().atan2((lon - self.head).cos());
        let along = off * lat.cos();
        let path = 70f64.to_radians() * (1.0 - 2.0 * (((t + off / self.ahead) % 6000.0) / 6000.0));
        let width = if off * self.ahead > 0.0 { 0.12 } else { 1.0 };
        let g = (-((lat - path) / 0.28).powi(2)).exp() * (-(along / width).powi(2)).exp();
        self.glow * g.powf(0.6)
    }
}
