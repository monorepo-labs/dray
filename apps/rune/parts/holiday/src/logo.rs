//! The snow lying on the new-task page's logo (`logoSnow.ts`, `HolidayLogo.tsx`),
//! in the logo's own points: a 120 × 40 box with the 466 × 96 mark fitted to its width.

use std::sync::OnceLock;

use rune::Pixels;

use crate::raster::{Mask, letter};
use crate::runner::Act;

const LOGO_W: f64 = 120.0;
const LOGO_H: f64 = 40.0;
const K: f64 = LOGO_W / 466.0;
const TOP: f64 = (LOGO_H - 96.0 * K) / 2.0;

/// The snow reaches this far past the logo on every side: it stands above the letters.
pub const PAD: f64 = 6.0;
pub const SNOW_W: f64 = LOGO_W + PAD * 2.0;
pub const SNOW_H: f64 = LOGO_H + PAD * 2.0;

/// How deep it lies on a still page, from bare at 0 to full at 1; where it starts
/// on one that plays, and the seconds it takes from there to full.
const LIES: f64 = 0.645;
const BARE: f64 = 0.2;
const SETTLES: f64 = 16.0;

/// `public/assets/dray-logo.svg`, a path per letter, left to right.
#[rustfmt::skip]
const LETTERS: [&str; 5] = [
    "M48.2787 0C49.9989 5.053e-08 51.3934 1.4046 51.3934 3.13726V8.78431C51.3934 17.4476 58.3661 24.4706 66.9672 24.4706H72.8852C74.6055 24.4706 76 25.8752 76 27.6078V68.3922C76 70.1248 74.6055 71.5294 72.8852 71.5294H66.9672C58.3661 71.5294 51.3934 78.5524 51.3934 87.2157V92.8627C51.3934 94.5954 49.9989 96 48.2787 96H0.155738C0.0697261 96 0 95.9298 0 95.8431V64.7843C0 64.6977 0.0697261 64.6275 0.155738 64.6275H29.2787C37.8798 64.6275 44.8525 57.6045 44.8525 48.9412V47.0588C44.8525 38.3955 37.8798 31.3726 29.2787 31.3726H0.155738C0.0697261 31.3726 0 31.3023 0 31.2157V0.156863C0 0.0702299 0.0697261 0 0.155738 0H48.2787Z",
    "M185 48.0973C185 54.9081 183.13 61.0378 179.391 66.4865C175.723 71.9351 170.438 76.2162 163.534 79.3297C156.703 82.4432 148.756 84 139.695 84H100V12H139.588C148.72 12 156.703 13.5568 163.534 16.6703C170.438 19.7189 175.723 24 179.391 29.5135C183.13 34.9622 185 41.1568 185 48.0973ZM141.098 69.6973C148.72 69.6973 154.941 67.8486 159.759 64.1514C164.577 60.3892 166.986 55.0378 166.986 48.0973C166.986 44.2054 165.835 40.6054 163.534 37.2973C161.305 33.9243 158.213 31.2649 154.258 29.3189C150.302 27.373 145.916 26.4 141.098 26.4H118.23V69.6973H141.098Z",
    "M263.573 84L241.47 60.7459H212.898V84H195V12H251.39C258.075 12 263.969 13.0054 269.072 15.0162C274.248 17.027 278.237 19.8487 281.04 23.4811C283.915 27.0487 285.353 31.2 285.353 35.9351V36.3243C285.353 42.4865 283.34 47.5784 279.315 51.6C275.362 55.6216 269.863 58.3135 262.819 59.6757L286 84H263.573ZM267.024 36.7135C267.024 33.0162 266.233 30.3243 264.652 28.6378C263.142 26.9514 261.201 25.9135 258.829 25.5243C256.457 25.1351 253.115 24.9405 248.802 24.9405C246.861 24.9405 245.208 24.973 243.842 25.0378C234.139 25.2324 223.824 25.3297 212.898 25.3297V47.8054H248.586H248.802C253.115 47.8054 256.457 47.6432 258.829 47.3189C261.201 46.9297 263.142 45.9568 264.652 44.4C266.233 42.7784 267.024 40.2162 267.024 36.7135Z",
    "M394 84H374.959L365.762 68.7243H315.238L306.041 84H287L330.384 12H350.616L394 84ZM340.554 26.7892L323.244 55.3946H357.756L340.554 26.7892Z",
    "M444.983 12H466L427.416 53.7405V84H407.477V53.8378L369 12H390.017L417.177 41.773L444.983 12Z",
];

/// Seeded, so it lies the same every time.
fn rng(seed: i32) -> impl FnMut() -> f64 {
    let mut s = seed;
    move || {
        s = s.wrapping_add(0x6d2b_79f5);
        let shift = |v: i32, by: u32| (v as u32 >> by) as i32;
        let mut t = (s ^ shift(s, 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ shift(t, 7)).wrapping_mul(61 | t)) ^ t;
        f64::from((t ^ shift(t, 14)) as u32) / 4_294_967_296.0
    }
}

/// Columns of snow per point.
const RES: usize = 5;
const COLS: usize = LOGO_W as usize * RES;
/// Growth is worked out once in this many steps and read between them.
const STEPS: usize = 40;
/// The deepest snow, on the flat tops. The capitals are 18.5 tall.
const DEPTH: f64 = 4.6;

struct Drift {
    /// How high the letter's top is at each column, where it has one.
    ground: Vec<Option<f64>>,
    steps: Vec<Vec<f64>>,
}

static MADE: OnceLock<Vec<Drift>> = OnceLock::new();

/// Whether it has been worked out this run, so it can be drawn at once.
pub fn settled() -> bool {
    MADE.get().is_some()
}

/// Snow settling on the letters' own tops: it is laid down evenly, slides where
/// it is steeper than snow holds, and drops off an edge. So the flat tops carry a
/// cap, the A's sides stay bare and the Y's fork fills. A letter at a time, or the
/// gap between the A and the Y fills like a well. Worked out once a run, off the
/// window's own thread.
fn drifts() -> &'static [Drift] {
    MADE.get_or_init(|| LETTERS.iter().enumerate().map(|(n, d)| settle_on(d, n)).collect())
}

fn settle_on(d: &str, which: usize) -> Drift {
    let res = RES as f64;
    let mut mask = Mask::new(COLS, LOGO_H as usize * RES);
    mask.fill(&letter(d, |[x, y]| [x * K * res, (TOP + y * K) * res]));
    let top = |x: usize| (0..mask.h).find(|y| mask.at(x, *y) > 0.5);
    let ground: Vec<_> = (0..COLS).map(|x| top(x).map(|y| LOGO_H - y as f64 / res)).collect();
    let from = ground.iter().position(Option::is_some).unwrap_or(0);
    let to = ground.iter().rposition(Option::is_some).map_or(0, |n| n + 1);
    // Under a gap in a letter there is nothing to lie on.
    let floor: Vec<f64> = ground.iter().map(|g| g.unwrap_or(-1.0)).collect();

    let mut rand = rng(7 + which as i32);
    let bumps: [[f64; 2]; 5] = std::array::from_fn(|_| [0.15 + rand() * 0.45, rand() * 6.3]);
    let lay = |i: usize| 1.0 + 0.09 * bumps.iter().map(|[f, p]| (i as f64 / res * f + p).sin()).sum::<f64>();
    let lay: Vec<f64> = (0..COLS).map(lay).collect();
    let hold = 0.95 / res;
    let mut h = vec![0.0_f64; COLS];
    let mut steps = vec![vec![0.0; COLS]];
    for s in 1..=STEPS {
        for i in from..to {
            h[i] += (DEPTH / STEPS as f64) * lay[i];
        }
        for pass in 0..120 {
            for j in from..to {
                let i = if pass % 2 == 1 { to - 1 - (j - from) } else { j };
                for n in [i.checked_sub(1), Some(i + 1)] {
                    if h[i] <= 0.0 {
                        break;
                    }
                    let Some(n) = n.filter(|n| (from..to).contains(n)) else {
                        h[i] = 0.0;
                        continue;
                    };
                    let over = floor[i] + h[i] - floor[n] - h[n] - hold;
                    if over > 0.0 {
                        let moves = h[i].min(over / 2.0);
                        h[i] -= moves;
                        h[n] += moves;
                    }
                }
            }
        }
        // Rounded over at the shoulders, as snow is, rather than a cone's straight side.
        let cap = DEPTH * s as f64 / STEPS as f64;
        let round = |v: &f64| {
            let up = (v / cap / 1.05).min(1.0) * std::f64::consts::FRAC_PI_2;
            cap * up.sin().powf(0.85) + (v - cap * 1.05).max(0.0)
        };
        let round: Vec<f64> = h.iter().map(round).collect();
        const R: usize = 4;
        let mut soft = vec![0.0; COLS];
        for i in from..to {
            let near = i.saturating_sub(R).max(from)..=(i + R).min(to - 1);
            let level: Vec<f64> = near
                .filter(|at| (floor[*at] - floor[i]).abs() <= 1.0)
                .map(|at| round[at])
                .collect();
            soft[i] = level.iter().sum::<f64>() / level.len() as f64;
        }
        steps.push(soft);
    }
    Drift { ground, steps }
}

/// A place down the box, and the colour there.
type Stops = &'static [(f64, [f64; 3])];

const DARK: Stops = &[(0.0, [255.0, 255.0, 255.0]), (1.0, [207.0, 220.0, 243.0])];
// White on a white page, so it is its own shade that draws it.
const LIGHT: Stops = &[
    (0.0, [234.0, 240.0, 248.0]),
    (0.35, [213.0, 223.0, 238.0]),
    (1.0, [180.0, 195.0, 218.0]),
];

/// The snow as deep as `snow`, 0 to 1: straight sRGB, `scale` px to a point.
fn draw(drifts: &[Drift], snow: f64, night: bool, scale: f64) -> (u32, u32, Vec<u8>) {
    let mut mask = Mask::new((SNOW_W * scale) as usize, (SNOW_H * scale) as usize);
    let at = snow.min(1.0) * STEPS as f64;
    let step = (at as usize).min(STEPS - 1);
    let res = RES as f64;
    let place = |x: f64, y: f64| [(x + PAD) * scale, (y + PAD) * scale];
    for Drift { ground, steps } in drifts {
        let deep = |c: usize| steps[step][c] + (steps[step + 1][c] - steps[step][c]) * (at - step as f64);
        let lies: Vec<Option<(f64, f64)>> = (0..COLS)
            .map(|c| ground[c].map(|g| (g, deep(c))).filter(|(_, h)| *h > 0.1))
            .collect();
        for run in lies.split(Option::is_none).filter(|run| !run.is_empty()) {
            let from = (run.as_ptr() as usize - lies.as_ptr() as usize) / size_of::<Option<(f64, f64)>>();
            let x = |n: usize| ((from + n) as f64 + 0.5) / res;
            let run: Vec<(f64, f64)> = run.iter().flatten().copied().collect();
            let mut points = vec![place(from as f64 / res, LOGO_H - run[0].0 + 0.25)];
            points.extend(run.iter().enumerate().map(|(n, (g, h))| place(x(n), LOGO_H - g - h)));
            points.extend(
                run.iter()
                    .enumerate()
                    .rev()
                    .map(|(n, (g, _))| place(x(n), LOGO_H - g + 0.3)),
            );
            mask.fill(&[points]);
        }
    }
    let stops = if night { DARK } else { LIGHT };
    let mut out = vec![0; mask.w * mask.h * 4];
    for y in 0..mask.h {
        let down = (((y as f64 + 0.5) / scale - PAD - (TOP - DEPTH)) / (DEPTH + 12.0)).clamp(0.0, 1.0);
        let n = stops.iter().skip(1).position(|s| down <= s.0).unwrap_or(0);
        let ((a, from), (b, to)) = (stops[n], stops[n + 1]);
        let rgb: [u8; 3] = std::array::from_fn(|c| (from[c] + (to[c] - from[c]) * (down - a) / (b - a)).round() as u8);
        for x in 0..mask.w {
            let much = mask.at(x, y);
            if much > 0.0 {
                let px = &mut out[(y * mask.w + x) * 4..][..4];
                px[..3].copy_from_slice(&rgb);
                px[3] = (much * 0.85 * 255.0).round() as u8;
            }
        }
    }
    (mask.w as u32, mask.h as u32, out)
}

/// What the snow goes by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub night: bool,
    /// The page holds still, and so does the snow.
    pub still: bool,
    pub scale: f32,
}

/// Snow on the letters, settling as the scene opens and then done.
pub struct Snow {
    pub drawn: Pixels,
    look: Look,
    snow: f64,
    once_drawn: Option<Box<dyn FnOnce() + Send>>,
}

impl Snow {
    pub fn new() -> Snow {
        Snow {
            drawn: Pixels::from_rgba(1, 1, vec![0; 4]),
            look: Look::default(),
            snow: BARE,
            once_drawn: None,
        }
    }

    /// Says when there is first something to show.
    pub fn once_drawn(&mut self, then: impl FnOnce() + Send + 'static) {
        self.once_drawn = Some(Box::new(then));
    }
}

impl Act for Snow {
    type Say = Look;

    fn hear(&mut self, look: Look) {
        self.look = look;
    }

    fn fps(&self) -> f64 {
        12.0
    }

    fn step(&mut self, dt: f64) -> bool {
        if self.look.still {
            return false;
        }
        self.snow = (self.snow + dt * (1.0 - BARE) / SETTLES).min(1.0);
        self.snow < 1.0
    }

    fn draw(&mut self) {
        let Look { night, still, scale } = self.look;
        let scale = f64::from(scale).max(2.0);
        let (w, h, px) = draw(drifts(), if still { LIES } else { self.snow }, night, scale);
        self.drawn.set(w, h, px);
        if let Some(then) = self.once_drawn.take() {
            then();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_lies_deep_on_flat_tops_and_slides_off_the_sides_of_the_a() {
        let all = drifts();
        let deepest = |d: &Drift| d.steps[STEPS].iter().copied().fold(0.0, f64::max);
        for d in all {
            assert!(deepest(d) > DEPTH * 0.6, "{}", deepest(d));
        }
        let a = &all[3];
        let side = a.ground.iter().position(Option::is_some).unwrap() + 30;
        assert!(a.steps[STEPS][side] < 1.0, "{}", a.steps[STEPS][side]);
    }

    #[test]
    fn it_only_ever_gets_deeper() {
        let lying = |snow| {
            let (_, _, px) = draw(drifts(), snow, true, 2.0);
            px.iter().skip(3).step_by(4).map(|a| u64::from(*a)).sum::<u64>()
        };
        assert_eq!(lying(0.0), 0);
        assert!(lying(BARE) > 0 && lying(BARE) < lying(LIES) && lying(LIES) < lying(1.0));
    }

    #[test]
    fn it_settles_for_sixteen_seconds_and_a_still_page_not_at_all() {
        let mut snow = Snow::new();
        let mut ticks = 1;
        while snow.step(1.0 / 12.0) {
            ticks += 1;
        }
        assert!((191..=193).contains(&ticks), "{ticks}");
        snow.hear(Look {
            still: true,
            ..Look::default()
        });
        assert!(!snow.step(1.0 / 12.0));
    }
}
