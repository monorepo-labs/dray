//! The scene for a machine with no GPU, or a reader who asked for less motion
//! (`HolidayStill.tsx`, `picture.ts`, `stillSnow.ts`): one still, painted once
//! and again only where the page or its composer changes size.

use std::sync::OnceLock;

use rune::Pixels;

use crate::art::{Art, load};
use crate::atlas::Atlas;
use crate::fit::{Fit, HIGH, Rect, SEAM, WIDE, fit};
use crate::page::Surroundings;
use crate::rime::at_rest;
use crate::runner::Act;
use crate::stage::Picture;
use crate::world::STAR;

const GLOW: [[f32; 3]; 6] = [
    [255.0, 74.0, 60.0],
    [255.0, 186.0, 84.0],
    [70.0, 226.0, 110.0],
    [84.0, 140.0, 255.0],
    [255.0, 92.0, 170.0],
    [255.0, 190.0, 96.0],
];
/// Nearer than this a flake hangs in front of the picture, else behind it.
const FRONT: f64 = 0.25;
/// How far past the words the picture gives way, in points.
const SOFT: f64 = 30.0;

/// Premultiplied sRGB, 0 to 255 in each: as it is painted, and as it is kept.
type Px = [f32; 4];
type Kept = [u8; 4];

fn keep(p: &Px) -> Kept {
    p.map(|v| v.round() as u8)
}
fn taken(p: &Kept) -> Px {
    p.map(f32::from)
}

fn over(to: &mut Px, from: Px) {
    let left = 1.0 - from[3] / 255.0;
    for c in 0..4 {
        to[c] = from[c] + to[c] * left;
    }
}

/// A sheet to paint on, `scale` px to a point.
struct Canvas {
    w: usize,
    h: usize,
    scale: f64,
    px: Vec<Px>,
}

impl Canvas {
    fn new(w: usize, h: usize, scale: f64) -> Canvas {
        Canvas {
            w,
            h,
            scale,
            px: vec![[0.0; 4]; w * h],
        }
    }

    /// A round blot that fades by `stops`, each how far out and how much of it is left.
    fn blot(&mut self, rgb: [f32; 3], stops: &[[f64; 2]], [x, y, r]: [f64; 3], alpha: f64) {
        let s = self.scale;
        let span = |c: f64, most: usize| {
            let (a, z) = (((c - r) * s).floor(), ((c + r) * s).ceil());
            a.max(0.0) as usize..(z.max(0.0) as usize).min(most)
        };
        for py in span(y, self.h) {
            for px in span(x, self.w) {
                let far = ((px as f64 + 0.5) / s - x).hypot((py as f64 + 0.5) / s - y) / r;
                let Some(n) = stops.iter().position(|s| far < s[0]) else {
                    continue;
                };
                let ([a0, v0], [a1, v1]) = (stops[n.saturating_sub(1)], stops[n]);
                let a = ((v0 + (v1 - v0) * (far - a0) / (a1 - a0)) * alpha) as f32;
                over(
                    &mut self.px[py * self.w + px],
                    [rgb[0] * a, rgb[1] * a, rgb[2] * a, 255.0 * a],
                );
            }
        }
    }

    fn straight(&self) -> Vec<u8> {
        let mut out = vec![0; self.px.len() * 4];
        for (to, p) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&self.px)
            .filter(|(_, p)| p[3] > 0.0)
        {
            for c in 0..3 {
                to[c] = (p[c] * 255.0 / p[3]).round() as u8;
            }
            to[3] = p[3].round() as u8;
        }
        out
    }
}

/// Across and down the page as fractions of it, and how close it is.
struct Flake {
    x: f64,
    y: f64,
    near: f64,
}

/// The same flakes in the same places each time, and more on a bigger page.
fn flakes(w: f64, h: f64) -> Vec<Flake> {
    let mut seed = 91_u32;
    let mut rand = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        f64::from(seed >> 8) / 16_777_216.0
    };
    let many = ((w * h) / 6200.0).round() as usize;
    // Most are far off: small and faint.
    let flake = |_| Flake {
        near: rand().powf(2.2),
        x: rand(),
        y: rand(),
    };
    (0..many).map(flake).collect()
}

/// How much shows at a spot: a sixth of it behind the words, all well clear.
fn clear(words: Option<Rect>, x: f64, y: f64) -> f64 {
    let Some(words) = words else { return 1.0 };
    let dx = (words.x - x).max(0.0).max(x - words.x - words.w);
    let dy = (words.y - y).max(0.0).max(y - words.y - words.h);
    0.16 + 0.84 * (dx.hypot(dy) / 46.0).min(1.0)
}

struct On {
    w: f64,
    h: f64,
    k: f64,
    night: bool,
    words: Option<Rect>,
}

/// The flakes in front of the picture, or those behind it.
fn draw_flakes(to: &mut Canvas, all: &[Flake], front: bool, on: &On) {
    let rgb = if on.night {
        [236.0, 243.0, 255.0]
    } else {
        [164.0, 186.0, 214.0]
    };
    for p in all.iter().filter(|p| (p.near > FRONT) == front) {
        let (x, y) = (p.x * on.w, p.y * (on.h - if front { 35.0 } else { 79.0 } * on.k));
        let alpha = (0.34 + p.near * 0.5) * (y / 70.0).min(1.0) * clear(on.words, x, y);
        let stops = [[0.0, 1.0], [0.42, 0.86], [0.72, 0.26], [1.0, 0.0]];
        to.blot(rgb, &stops, [x, y, 1.1 + p.near * 2.6], alpha);
    }
}

/// The glow about each lamp on the two lit trees.
fn draw_lamps(to: &mut Canvas, on: &On) {
    for (lx, ly, c, _) in &Atlas::get().lamps {
        let x = if *lx < WIDE / 2.0 {
            lx * on.k
        } else {
            on.w - (WIDE - lx) * on.k
        };
        let y = on.h - ly * on.k;
        let star = *c == STAR;
        let alpha = if star { 0.42 } else { 0.44 } * if on.night { 1.0 } else { 0.7 } * clear(on.words, x, y);
        let stops = [[0.0, 1.0], [0.25, 0.36], [1.0, 0.0]];
        to.blot(GLOW[*c], &stops, [x, y, if star { 40.0 } else { 11.0 } * on.k], alpha);
    }
}

/// `of` drawn `w` × `h`, each px the mean of what it covers or, past its own
/// size, between its neighbours.
fn resized(of: &[Kept], (fw, fh): (usize, usize), (w, h): (usize, usize)) -> Vec<Px> {
    /// The px to blend for each one drawn: the first, and how much of each from there.
    fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
        let per = from as f64 / to as f64;
        let reach = per.max(1.0);
        let weigh = |n: usize| {
            let mid = (n as f64 + 0.5) * per - 0.5;
            let first = (mid - reach).ceil().max(0.0) as usize;
            let last = ((mid + reach).floor().max(0.0) as usize).min(from - 1);
            let first = first.min(last);
            let each: Vec<f64> = (first..=last)
                .map(|at| (1.0 - (at as f64 - mid).abs() / reach).max(1e-6))
                .collect();
            let sum: f64 = each.iter().sum();
            (first, each.iter().map(|v| (v / sum) as f32).collect())
        };
        (0..to).map(weigh).collect()
    }
    let blend = |line: &dyn Fn(usize) -> Px, (first, each): &(usize, Vec<f32>)| {
        let mut out = [0.0; 4];
        for (n, much) in each.iter().enumerate() {
            let p = line(first + n);
            for c in 0..4 {
                out[c] += p[c] * much;
            }
        }
        out
    };
    let across = weights(fw, w);
    let mut thin = Vec::with_capacity(w * fh);
    for row in of.chunks_exact(fw) {
        thin.extend(across.iter().map(|at| blend(&|x| taken(&row[x]), at)));
    }
    let down = weights(fh, h);
    let mut out = Vec::with_capacity(w * h);
    for at in &down {
        out.extend((0..w).map(|x| blend(&|y| thin[y * w + x], at)));
    }
    out
}

/// The picture's foot of a page `w` wide, `high` px of it.
struct Flat {
    w: f64,
    scale: f64,
    high: usize,
    px: Vec<Kept>,
}

/// The picture's two halves at the foot of a page `w` wide, the right one fading
/// in over the left where they meet.
fn flatten(of: &[Kept], size: (usize, usize), w: f64, scale: f64) -> Flat {
    let Fit { k, x: seam } = fit(w);
    let whole = ((WIDE * k * scale).round() as usize, (HIGH * k * scale).round() as usize);
    let all = resized(of, size, whole);
    let mut out = Canvas::new((w * scale).round() as usize, whole.1, scale);
    let left = (((seam + SEAM / 2.0) * scale).round() as usize).min(out.w);
    let right = (((w - seam + SEAM / 2.0) * scale).round() as usize).min(out.w);
    let start = out.w - right;
    for y in 0..out.h {
        let (from, to) = (&all[y * whole.0..][..whole.0], &mut out.px[y * out.w..][..out.w]);
        to[..left].copy_from_slice(&from[..left]);
        for (n, p) in from[whole.0 - right..].iter().enumerate() {
            let a = ((n as f64 + 0.5) / (SEAM * scale)).min(1.0) as f32;
            over(&mut to[start + n], p.map(|v| v * a));
        }
    }
    Flat {
        w,
        scale,
        high: out.h,
        px: out.px.iter().map(keep).collect(),
    }
}

/// The picture gives way behind the words, as the shadow of a box about them
/// would take it out: `top` is where on the page the picture begins.
fn give_way(px: &mut Canvas, words: Rect, top: f64) {
    let scale = px.scale;
    // A canvas blurs a shadow by half what it is asked.
    let under = |n: usize, from: f64, long: f64| {
        let at = (n as f64 + 0.5) / scale;
        below((at - from) / SOFT) - below((at - from - long) / SOFT)
    };
    let (wide, high) = (words.w + SOFT * 2.0, words.h + SOFT * 2.0);
    let across: Vec<f64> = (0..px.w).map(|x| under(x, words.x - SOFT, wide)).collect();
    for y in 0..px.h {
        let down = under(y, words.y - top - SOFT, high);
        for (p, across) in px.px[y * px.w..][..px.w].iter_mut().zip(&across) {
            let left = (1.0 - 0.84 * across * down) as f32;
            *p = p.map(|v| v * left);
        }
    }
}

/// How much of a bell curve lies below `x` of its widths.
fn below(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.231_641_9 * x.abs());
    let tail = (-x * x / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt()
        * t
        * (0.319_381_530 + t * (-0.356_563_782 + t * (1.781_477_937 + t * (-1.821_255_978 + t * 1.330_274_429))));
    if x < 0.0 { tail } else { 1.0 - tail }
}

/// The scene as one picture, its px premultiplied.
struct Winter {
    size: (usize, usize),
    px: Vec<Kept>,
}

/// The picture for a mode, decoded once a run.
fn winter(night: bool) -> Option<&'static Winter> {
    static MADE: [OnceLock<Option<Winter>>; 2] = [const { OnceLock::new() }; 2];
    let make = || {
        let Picture { w, h, rgba } = load(Art::Winter, night)?;
        let premultiplied = |p: &[u8; 4]| {
            let [r, g, b, a] = p.map(f32::from);
            keep(&[r * a / 255.0, g * a / 255.0, b * a / 255.0, a])
        };
        Some(Winter {
            size: (w, h),
            px: rgba.as_chunks::<4>().0.iter().map(premultiplied).collect(),
        })
    };
    MADE[usize::from(night)].get_or_init(make).as_ref()
}

pub struct Still {
    /// The whole page, and the frost in its corner.
    pub page: Pixels,
    pub ice: Pixels,
    around: Surroundings,
    picture: Option<(bool, &'static Winter)>,
    flat: Option<Flat>,
    drawn: Option<Surroundings>,
}

impl Still {
    pub fn new() -> Still {
        let blank = || Pixels::from_rgba(1, 1, vec![0; 4]);
        Still {
            page: blank(),
            ice: blank(),
            around: Surroundings::default(),
            picture: None,
            flat: None,
            drawn: None,
        }
    }

    /// Whether it has a page to lie on.
    pub fn ready(&self) -> bool {
        self.around.size().is_some()
    }

    fn load(&mut self) {
        let night = self.around.night;
        if self.picture.is_none_or(|(was, _)| was != night) {
            self.flat = None;
            self.picture = winter(night).map(|winter| (night, winter));
        }
    }

    fn paint(&mut self, w: f64, h: f64) {
        let scale = f64::from(self.around.scale);
        let Some((night, Winter { size, px })) = &self.picture else {
            return;
        };
        if self.flat.as_ref().is_none_or(|f| (f.w, f.scale) != (w, scale)) {
            self.flat = Some(flatten(px, *size, w, scale));
        }
        let Some(flat) = &self.flat else { return };
        let words = self.around.words();
        let on = On {
            w,
            h,
            k: fit(w).k,
            night: *night,
            words,
        };
        let snow = flakes(w, h);
        let mut to = Canvas::new((w * scale).round() as usize, (h * scale).round() as usize, scale);
        draw_flakes(&mut to, &snow, false, &on);

        let top = h - flat.high as f64 / scale;
        let mut ground = Canvas {
            w: to.w,
            h: flat.high,
            scale,
            px: flat.px.iter().map(taken).collect(),
        };
        if let Some(words) = words.filter(|r| r.y + r.h + SOFT * 2.0 > top) {
            give_way(&mut ground, words, top);
        }
        // On a page lower than the picture, its top is cut off.
        let skip = flat.high.saturating_sub(to.h);
        let start = (to.h + skip - flat.high) * to.w;
        for (to, from) in to.px[start..].iter_mut().zip(&ground.px[skip * to.w..]) {
            over(to, *from);
        }

        draw_flakes(&mut to, &snow, true, &on);
        draw_lamps(&mut to, &on);
        self.page.set(to.w as u32, to.h as u32, to.straight());
        let (w, h, ice) = at_rest(*night, scale.max(2.0), self.around.keep()[0]);
        self.ice.set(w, h, ice);
    }
}

impl Act for Still {
    type Say = Surroundings;

    fn hear(&mut self, around: Surroundings) {
        self.around = around;
    }

    fn fps(&self) -> f64 {
        60.0
    }

    fn step(&mut self, _: f64) -> bool {
        false
    }

    fn draw(&mut self) {
        // Turning it off only hides it.
        let around = Surroundings {
            on: true,
            ..self.around
        };
        let Some((w, h)) = around.size().filter(|_| self.drawn != Some(around)) else {
            return;
        };
        self.drawn = Some(around);
        self.load();
        self.paint(w, h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_flakes_fall_in_the_same_places() {
        let (a, b) = (flakes(1000.0, 620.0), flakes(1000.0, 620.0));
        assert_eq!(a.len(), 100);
        assert!(a.iter().zip(&b).all(|(a, b)| (a.x, a.y, a.near) == (b.x, b.y, b.near)));
        assert!(a.iter().filter(|f| f.near < FRONT).count() > 40);
    }

    #[test]
    fn a_flat_colour_stays_as_it_is_at_any_size() {
        let flat = vec![[10, 20, 30, 40]; 60];
        for size in [(5, 3), (10, 6), (23, 17)] {
            let got = resized(&flat, (10, 6), size);
            assert_eq!(got.len(), size.0 * size.1);
            assert!(got.iter().all(|p| {
                p.iter()
                    .zip([10.0, 20.0, 30.0, 40.0])
                    .all(|(a, b)| (a - b).abs() < 0.01)
            }));
        }
    }

    #[test]
    fn the_picture_all_but_goes_behind_the_words_and_stays_whole_well_clear() {
        let mut px = Canvas::new(600, 200, 1.0);
        px.px.fill([255.0; 4]);
        give_way(
            &mut px,
            Rect {
                x: 200.0,
                y: 0.0,
                w: 200.0,
                h: 200.0,
            },
            0.0,
        );
        let at = |x: usize| px.px[100 * 600 + x][3] / 255.0;
        assert!((at(300) - 0.16).abs() < 0.01);
        assert!(at(0) > 0.99);
    }
}
