//! Frost on the page as if it were cold glass (`rime.ts`). At rest there is a
//! little in one corner. The cursor is warm: it melts what it crosses, and behind
//! it a thin skin of ice grows back in along the path and is gone a few seconds on.
//!
//! Places here are points from the corner's top left. How it looks is the
//! shader's; [`at_rest`] is the same for a page that holds still.

use crate::ice::{self, smooth};
use crate::world::Point;

/// Points to a cell of the warmth map.
const CELL: f64 = 6.0;
/// Seconds from melted to gone.
const COOL: f64 = 5.5;
/// Seconds the cursor lies still before it warms nothing.
const IDLE: f64 = 0.6;
/// How far the corner's ice reaches along the foot and up the side.
const REACH: [f64; 2] = [215.0, 165.0];
/// The corner the ice keeps to, which is all of the page it is drawn on.
pub const CORNER: [f64; 2] = [340.0, 260.0];
const COLS: usize = 57;
const ROWS: usize = 44;

/// What the ice keeps clear of, from the corner's top left, and from how far off
/// it starts to thin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keep {
    pub at: [f64; 4],
    pub near: f64,
}

pub const NOTHING: Keep = Keep {
    at: [-9999.0, -9999.0, 0.0, 0.0],
    near: 3.0,
};

pub struct Frost {
    keep: [Keep; 2],
    warm: Vec<f32>,
    /// The cells that hold any warmth, as left, top, right and bottom.
    spot: Option<[usize; 4]>,
    thawing: bool,
    at: Option<Point>,
    was: Option<Point>,
    light: Point,
    near: f64,
    /// Seconds the cursor has not moved.
    still: f64,
    /// 0 to have it freeze over now, 1 for ice already there.
    grown: f64,
}

impl Frost {
    pub fn new(grown: f64) -> Frost {
        Frost {
            keep: [NOTHING; 2],
            warm: vec![0.0; COLS * ROWS],
            spot: None,
            thawing: false,
            at: None,
            was: None,
            light: Point::default(),
            near: 0.0,
            still: 0.0,
            grown,
        }
    }

    /// The composer and the snowflake, as they lie now.
    pub fn keep_clear(&mut self, keep: [Keep; 2]) {
        self.keep = keep;
    }

    /// The cursor over the corner, or none once it has left.
    pub fn point(&mut self, at: Option<Point>) {
        self.at = at;
        if at.is_none() {
            self.was = None;
        }
    }

    /// The ice runs back the way it came, or in again.
    pub fn thaw(&mut self, going: bool) {
        self.thawing = going;
    }

    /// Whether it has more to draw: the cursor is at play or has just been, or
    /// the corner is freezing over or thawing.
    pub fn busy(&self) -> bool {
        let moving = self.at.is_some() && (self.still < IDLE || self.was != self.at);
        moving || self.spot.is_some() || self.near > 0.0 || self.grown != if self.thawing { 0.0 } else { 1.0 }
    }

    /// Runs `dt` seconds on.
    pub fn step(&mut self, dt: f64) {
        self.grown = if self.thawing {
            (self.grown - dt / 0.9).max(0.0)
        } else {
            (self.grown + dt / 1.8).min(1.0)
        };
        self.cool(dt);

        self.still = if self.at.is_some() && self.at == self.was {
            self.still + dt
        } else {
            0.0
        };
        // Left where it is, it stops warming, and the glass goes quiet around it.
        let warms = self.at.filter(|_| self.still < IDLE);
        self.near += (if warms.is_some() { 1.0 } else { 0.0 } - self.near) * (dt * 5.0).min(1.0);
        if self.near < 0.002 {
            self.near = 0.0;
        }
        if let Some(at) = warms {
            let from = self.was.unwrap_or(at);
            let far = (at.x - from.x).hypot(at.y - from.y);
            let n = (far / 8.0).ceil().max(1.0);
            let heat = if far > 0.5 { 0.34 } else { dt * 2.4 };
            for i in 1..=n as usize {
                let u = i as f64 / n;
                self.melt(from.x + (at.x - from.x) * u, from.y + (at.y - from.y) * u, heat);
            }
            self.light = at;
            self.was = Some(at);
        }
    }

    fn cool(&mut self, dt: f64) {
        let Some(s) = self.spot.take() else { return };
        for j in s[1]..=s[3] {
            for i in s[0]..=s[2] {
                let warm = &mut self.warm[j * COLS + i];
                if *warm <= 0.0 {
                    continue;
                }
                *warm = (*warm - (dt / COOL) as f32).max(0.0);
                if *warm > 0.0 {
                    self.spot = Some(widen(self.spot, i, j));
                }
            }
        }
    }

    fn melt(&mut self, x: f64, y: f64, heat: f64) {
        const R: f64 = 46.0;
        let span = |v: f64, most: usize| {
            let from = ((v - R) / CELL).floor().max(0.0) as usize;
            let to = ((v + R) / CELL).ceil() + 1.0;
            from..(to.max(0.0) as usize).min(most)
        };
        for j in span(y, ROWS) {
            for i in span(x, COLS) {
                let d = ((i as f64 + 0.5) * CELL - x).hypot((j as f64 + 0.5) * CELL - y) / R;
                if d >= 1.0 {
                    continue;
                }
                let most = (1.0 - d * d).powf(1.4) as f32;
                let warm = &mut self.warm[j * COLS + i];
                // Up to what this distance can reach, so standing still never spreads.
                if *warm < most {
                    *warm = most.min(*warm + (heat * (1.0 - d * d)) as f32);
                }
                self.spot = Some(widen(self.spot, i, j));
            }
        }
    }

    /// The warmth map, a byte a cell, top row first, with its columns and rows.
    pub fn warmth(&self) -> (usize, usize, Vec<u8>) {
        (COLS, ROWS, self.warm.iter().map(|v| (v * 255.0) as u8).collect())
    }

    /// Whether any of the corner is warm.
    pub fn warm(&self) -> bool {
        self.spot.is_some()
    }

    /// What the shader is told of it.
    pub fn said(&self) -> [f64; 14] {
        let [a, b] = self.keep;
        [
            self.grown,
            self.near,
            self.light.x,
            self.light.y,
            a.at[0],
            a.at[1],
            a.at[2],
            a.at[3],
            a.near,
            b.at[0],
            b.at[1],
            b.at[2],
            b.at[3],
            b.near,
        ]
    }
}

fn widen(s: Option<[usize; 4]>, i: usize, j: usize) -> [usize; 4] {
    let s = s.unwrap_or([i, j, i, j]);
    [s[0].min(i), s[1].min(j), s[2].max(i), s[3].max(j)]
}

fn fract(v: f32) -> f32 {
    v - v.floor()
}
/// The shader's own grain, in its own floats, so a still page has the same.
fn grain(x: f32, y: f32) -> f32 {
    let (x, y) = (fract(x * 123.34), fract(y * 456.21));
    let more = x * (x + 45.32) + y * (y + 45.32);
    fract((x + more) * (y + more))
}
fn soft(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let ease = |f: f32| f * f * (3.0 - 2.0 * f);
    let (u, v) = (ease(x - i), ease(y - j));
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(
        mix(grain(i, j), grain(i + 1.0, j), u),
        mix(grain(i, j + 1.0), grain(i + 1.0, j + 1.0), u),
        v,
    )
}

/// The corner's ice with nothing warm by it, as the shader has it: straight sRGB,
/// `scale` px to a point.
pub fn at_rest(night: bool, scale: f64, words: Keep) -> (u32, u32, Vec<u8>) {
    let (w, h) = (
        (CORNER[0] * scale).round() as usize,
        (CORNER[1] * scale).round() as usize,
    );
    let tile = ice::tile();
    let spot = |x: f64, y: f64| {
        let fine = ice::FINE as f64;
        let x = (x * fine - 0.5).clamp(0.0, ice::WIDE as f64 - 1.0);
        let y = (y * fine - 0.5).clamp(0.0, ice::HIGH as f64 - 1.0);
        let (i, j) = (x as usize, y as usize);
        let (u, v) = (x.fract() as f32, y.fract() as f32);
        let at = |i: usize, j: usize| tile[j.min(ice::HIGH - 1) * ice::WIDE + i.min(ice::WIDE - 1)];
        let mix = |a: ice::Spot, b: ice::Spot, t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        mix(
            mix(at(i, j), at(i + 1, j), u),
            mix(at(i, j + 1), at(i + 1, j + 1), u),
            v,
        )
    };
    let (lo, hi) = if night {
        ([0.60, 0.72, 0.84], [0.95, 0.98, 1.0])
    } else {
        ([0.60, 0.74, 0.88], [0.36, 0.54, 0.76])
    };
    let mut out = vec![0; w * h * 4];
    for (n, to) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (((n % w) as f64 + 0.5) / scale, ((n / w) as f64 + 0.5) / scale);
        let cover = 1.0 - (x / REACH[0]).powf(0.56) - ((CORNER[1] - y) / REACH[1]).powf(0.56)
            + (f64::from(soft((x / 19.0) as f32, (y / 19.0) as f32)) - 0.5) * 0.34;
        if cover <= -0.1 {
            continue;
        }
        let [bright, born] = spot(x, y).map(f64::from);
        let off = |v: f64, from: f64, long: f64| (from - v).max(v - from - long).max(0.0);
        let [kx, ky, kw, kh] = words.at;
        let calm = 0.16 + 0.84 * (off(x, kx, kw).hypot(off(y, ky, kh)) / 46.0).min(1.0);
        let corner = smooth(0.0, 0.16, cover * 1.5 - born * 0.62) * smooth(-0.05, 0.6, cover) * calm;
        let fine = 0.75 + 0.5 * f64::from(grain((x * 2.0).floor() as f32, (y * 2.0).floor() as f32));
        let mist = smooth(-0.1, 1.0, cover).powf(1.4) * fine * calm;
        let a = (mist * (0.27 + 0.16 * bright) + corner * bright * 0.5) * if night { 1.0 } else { 0.9 };
        let m = (bright * if night { 1.1 } else { 1.0 }).min(1.0);
        for c in 0..3 {
            to[c] = ((lo[c] + (hi[c] - lo[c]) * m) * 255.0_f64).round() as u8;
        }
        to[3] = (a.clamp(0.0, 0.9) * 255.0).round() as u8;
    }
    (w as u32, h as u32, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: f64 = 1.0 / 60.0;

    fn rest(frost: &mut Frost, seconds: f64) -> f64 {
        let mut t = 0.0;
        while frost.busy() && t < seconds {
            frost.step(TICK);
            t += TICK;
        }
        t
    }

    #[test]
    fn it_freezes_over_then_rests_and_thaws_in_half_the_time() {
        let mut frost = Frost::new(0.0);
        let took = rest(&mut frost, 9.0);
        assert!((1.7..1.9).contains(&took), "{took}");
        frost.thaw(true);
        let took = rest(&mut frost, 9.0);
        assert!((0.8..1.0).contains(&took), "{took}");
    }

    #[test]
    fn what_the_cursor_melts_is_whole_again_once_it_has_cooled() {
        let mut frost = Frost::new(1.0);
        for n in 0..30 {
            frost.point(Some(Point {
                x: 20.0 + 3.0 * f64::from(n),
                y: 230.0,
            }));
            frost.step(TICK);
        }
        assert!(frost.warm() && frost.busy());
        frost.point(None);
        let took = rest(&mut frost, 12.0);
        assert!((3.0..COOL + 0.1).contains(&took), "{took}");
        assert!(!frost.warm());
    }

    #[test]
    fn a_cursor_left_lying_on_the_ice_stops_warming_it() {
        let mut frost = Frost::new(1.0);
        frost.point(Some(Point { x: 40.0, y: 230.0 }));
        assert!(rest(&mut frost, 20.0) < IDLE + COOL + 1.0);
    }
}
