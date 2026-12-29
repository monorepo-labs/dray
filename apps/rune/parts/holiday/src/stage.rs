//! Hands the living scene to its shader (`stage.ts`). React draws each part with
//! a WebGL call of its own; Rune gives an element one shader, so a whole frame is
//! written down as numbers in a small texture, sorted into squares of the page,
//! and [`scene.wgsl`](scene.wgsl) reads at each pixel what lies on its square.
//! One texture holds all a frame says, so no half of one is ever drawn.

use rune::Pixels;

use crate::atlas::{Atlas, Cut};
use crate::fit::Rect;
use crate::rime::Frost;
use crate::world::{Dot, Glows, Head, Item, Lit, Pose, World};

pub const SHADER: &str = include_str!("scene.wgsl");

/// Texels to a row of the frame, and the points to a side of a square. The
/// shader has both too.
const ROW: usize = 512;
const SQUARE: f64 = 32.0;
/// Where the squares begin, past what is said once.
const SQUARES: usize = 64;
/// Between the sheet's sizes, so one never runs into the next.
const GAP: usize = 4;

/// Straight sRGB pixels, a row after another.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// What the sampler undoes: it takes every texture for sRGB and hands back light,
/// so a byte that must come back as it went in is stored this way.
pub fn undone(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// The sheet of parts at three sizes in one texture: the whole, half of it
/// below, and a quarter beside that. Parts lie a few px apart: any smaller and
/// they would run together.
pub fn sheet(of: &Picture) -> Picture {
    let (w, h) = (of.w, of.h);
    let whole: Vec<[f32; 4]> = of
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = f32::from(p[3]) / 255.0;
            [
                f32::from(p[0]) * a,
                f32::from(p[1]) * a,
                f32::from(p[2]) * a,
                f32::from(p[3]),
            ]
        })
        .collect();
    let half = halved(&whole, w, h);
    let quarter = halved(&half, w / 2, h / 2);

    let mut out = Picture {
        w,
        h: h + GAP + h / 2,
        rgba: vec![0; w * (h + GAP + h / 2) * 4],
    };
    // Finer than a byte near white, so what is left over is spread as grain.
    let table: Vec<f32> = (0..=2550)
        .map(|v| (undone(f64::from(v) / 2550.0) * 255.0) as f32)
        .collect();
    let mut lay = |from: &[[f32; 4]], fw: usize, x0: usize, y0: usize| {
        let mut grain = 0x2545_f491_u32;
        for (y, row) in from.chunks_exact(fw).enumerate() {
            let at = ((y0 + y) * w + x0) * 4;
            for (to, p) in out.rgba[at..].as_chunks_mut::<4>().0.iter_mut().zip(row) {
                if p[3] == 0.0 {
                    continue;
                }
                for c in 0..3 {
                    grain ^= grain << 13;
                    grain ^= grain >> 17;
                    grain ^= grain << 5;
                    let v = table[(p[c] * 10.0).round() as usize];
                    to[c] = (v + (grain >> 16) as f32 / 65536.0) as u8;
                }
                to[3] = p[3].round() as u8;
            }
        }
    };
    lay(&whole, w, 0, 0);
    lay(&half, w / 2, 0, h + GAP);
    lay(&quarter, w / 4, w / 2 + GAP, h + GAP);
    out
}

fn halved(from: &[[f32; 4]], w: usize, h: usize) -> Vec<[f32; 4]> {
    let mut out = Vec::with_capacity((w / 2) * (h / 2));
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let at = 2 * y * w + 2 * x;
            let of = [from[at], from[at + 1], from[at + w], from[at + w + 1]];
            out.push(std::array::from_fn(|c| of.iter().map(|p| p[c]).sum::<f32>() / 4.0));
        }
    }
    out
}

/// What a frame says besides the world: the page it is on.
pub struct Page {
    pub scale: f64,
    pub fade: f64,
    pub night: bool,
    /// The frost takes a new mode at once; the picture, once it is there.
    pub frosts_at_night: bool,
    /// What the composer covers, from the bottom left.
    pub words: Option<Rect>,
    /// The sheet's own size, or none until there is one to draw from.
    pub sheet: Option<(usize, usize)>,
}

/// The textures the shader reads.
pub struct Stage {
    pub sheet: Pixels,
    pub frame: Pixels,
    pub marks: Pixels,
    pub ice: Pixels,
    rows: usize,
}

impl Stage {
    pub fn new() -> Stage {
        let blank = || Pixels::from_rgba(1, 1, vec![0; 4]);
        Stage {
            sheet: blank(),
            frame: blank(),
            marks: blank(),
            ice: blank(),
            rows: 0,
        }
    }

    pub fn draw(&mut self, world: &World, frost: Option<&Frost>, page: &Page) {
        let mut words = frame(world, frost, page);
        // It never shrinks, or its place in Rune's own texture moves each frame.
        self.rows = self.rows.max(words.len().div_ceil(ROW).next_multiple_of(16));
        words.resize(self.rows * ROW, 0);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        self.frame.set(ROW as u32, self.rows as u32, bytes);
    }

    /// Where the snow is trodden, with where the frost is warm below it.
    pub fn mark(&mut self, world: &World, frost: Option<&Frost>) {
        let (cols, rows) = (world.cols, world.rows);
        let warm = frost.map(Frost::warmth);
        let (wc, wr) = warm.as_ref().map_or((0, 0), |w| (w.0, w.1));
        let w = cols.max(wc).max(1);
        let mut out = vec![0; w * (rows + 1 + wr) * 4];
        for (n, v) in world.bytes.iter().enumerate() {
            out[((n / cols) * w + n % cols) * 4 + 3] = *v;
        }
        if let Some((_, _, bytes)) = warm {
            for (n, v) in bytes.iter().enumerate() {
                out[((rows + 1 + n / wc) * w + n % wc) * 4 + 3] = *v;
            }
        }
        self.marks.set(w as u32, (rows + 1 + wr) as u32, out);
    }
}

/// Numbers for the shader, four bytes each.
#[derive(Default)]
struct Said(Vec<u32>);

impl Said {
    fn n(&mut self, all: &[f64]) {
        self.0.extend(all.iter().map(|v| (*v as f32).to_bits()));
    }
    fn rect(&mut self, r: Rect) {
        self.n(&[r.x, r.y, r.w, r.h]);
    }
}

/// Which kind of thing a record is, in the shader's own numbers.
const DOT: u32 = 0;
const GROUND: u32 = 1;
const PART: u32 = 2;
const HEAD: u32 = 3;

fn frame(world: &World, frost: Option<&Frost>, page: &Page) -> Vec<u32> {
    let atlas = Atlas::get();
    let cols = (world.w / SQUARE).ceil().max(1.0) as usize;
    let rows = (world.h / SQUARE).ceil().max(1.0) as usize;
    let lean = world.lean();

    let mut out = Said::default();
    let truth = |on: bool| if on { 1.0 } else { 0.0 };
    let per = atlas.px / world.scale();
    out.n(&[page.fade, truth(page.night), cols as f64, per]);
    let none = Rect {
        x: -9999.0,
        y: -9999.0,
        w: 0.0,
        h: 0.0,
    };
    out.rect(page.words.unwrap_or(none));
    out.n(&[lean.front, lean.back, lean.high, truth(world.trodden())]);
    out.n(&world.seam());
    out.n(&[world.cols as f64, world.rows as f64]);
    let frosts = if frost.is_none() {
        0.0
    } else {
        1.0 + truth(page.frosts_at_night)
    };
    let (sw, sh) = page.sheet.unwrap_or((0, 0));
    let lod = (per / page.scale).log2().clamp(0.0, 2.0);
    out.n(&[sw as f64, sh as f64, lod, frosts]);
    if let Some(frost) = frost {
        out.n(&frost.said());
    }
    debug_assert!(out.0.len() <= SQUARES);
    out.0.resize(SQUARES + cols * rows, 0);

    let mut squares: Vec<Vec<u32>> = vec![Vec::new(); cols * rows];
    let mut records = Said::default();
    let items = if page.sheet.is_some() { world.draw() } else { Vec::new() };
    for item in &items {
        let at = records.0.len() as u32;
        let (kind, [l, b, r, t]) = match item {
            Item::Dot(dot) => (DOT, say_dot(&mut records, dot)),
            Item::Ground { cut, rect, right } => {
                records.rect(*rect);
                records.n(&[cut.u, cut.v, truth(*right)]);
                let reach = |y: f64| lean.front + (lean.back - lean.front) * y / lean.high;
                let (a, z) = (reach(0.0), reach(rect.y + rect.h));
                let [seam, soft] = world.seam();
                let (from, to) = if *right {
                    (seam - soft, rect.x + rect.w)
                } else {
                    (rect.x, seam + soft)
                };
                (GROUND, [from + a.min(z), rect.y, to + a.max(z), rect.y + rect.h])
            }
            Item::Part { cut, rect, pose, lit } => (PART, say_part(&mut records, cut, *rect, pose, lit.as_ref())),
            Item::Head { rect, pose, head } => (HEAD, say_head(&mut records, *rect, pose, head)),
        };
        let cell = |v: f64, most: usize| (v / SQUARE).floor().clamp(0.0, most as f64 - 1.0) as usize;
        if r < 0.0 || t < 0.0 || l > world.w || b > world.h {
            continue;
        }
        for y in cell(b, rows)..=cell(t, rows) {
            for x in cell(l, cols)..=cell(r, cols) {
                squares[y * cols + x].push(kind << 28 | at);
            }
        }
    }

    let listed: usize = squares.iter().map(Vec::len).sum();
    let mut at = out.0.len() as u32;
    let base = at + listed as u32;
    for (n, square) in squares.iter().enumerate() {
        // The last are what lies on top, so they are what is kept.
        let square = &square[square.len().saturating_sub(255)..];
        out.0[SQUARES + n] = at << 8 | square.len() as u32;
        at += square.len() as u32;
        out.0.extend(square.iter().map(|v| v + base));
    }
    out.0.resize(base as usize, 0);
    out.0.append(&mut records.0);
    out.0
}

fn say_dot(out: &mut Said, dot: &Dot) -> [f64; 4] {
    out.n(&[dot.x, dot.y]);
    let two = |v: f64, most: f64| ((v / most).clamp(0.0, 1.0) * 65535.0).round() as u32;
    out.0.push(two(dot.size, 1024.0) | two(dot.a, 1.0) << 16);
    let glows = match dot.glows {
        Glows::Snow => 0,
        Glows::Light => 1,
        Glows::Haze => 2,
    };
    let c = dot.c.map(|v| (v * 255.0).round() as u32);
    out.0.push(c[0] | c[1] << 8 | c[2] << 16 | glows << 24);
    let r = dot.size / 2.0;
    [dot.x - r, dot.y - r, dot.x + r, dot.y + r]
}

fn say_part(out: &mut Said, cut: &Cut, rect: Rect, pose: &Pose, lit: Option<&Lit>) -> [f64; 4] {
    out.rect(rect);
    out.n(&[cut.u, cut.v]);
    out.n(&pose.push);
    out.n(&pose.bend);
    out.n(&pose.wag);
    let [x, y, turn] = pose.spin;
    out.n(&[x, y, turn.sin(), turn.cos()]);
    match lit {
        Some(lit) => {
            out.n(&[lit.lamps.len() as f64, lit.off.u - cut.u, lit.off.v - cut.v]);
            for lamp in &lit.lamps {
                out.n(lamp);
            }
        }
        None => out.n(&[0.0; 3]),
    }
    reach(rect, pose)
}

fn say_head(out: &mut Said, rect: Rect, pose: &Pose, head: &Head) -> [f64; 4] {
    out.rect(rect);
    out.n(&pose.push);
    out.n(&pose.bend);
    out.n(&head.mid);
    out.n(&[head.r, head.shut]);
    out.n(head.eyes.as_flattened());
    for (cut, turn) in head.cuts.iter().zip(&head.turns) {
        out.n(&[cut.u, cut.v, cut.w, cut.h]);
        out.n(turn);
    }
    reach(rect, pose)
}

/// The box a part cannot leave as it is posed: left, bottom, right and top.
fn reach(rect: Rect, pose: &Pose) -> [f64; 4] {
    let [x, y, turn] = pose.spin;
    let (sin, cos) = turn.sin_cos();
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (cx, cy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let (dx, dy) = (rect.x + cx * rect.w - x, rect.y + cy * rect.h - y);
        let (px, py) = (x + dx * cos - dy * sin, y + dx * sin + dy * cos);
        b = [b[0].min(px), b[1].min(py), b[2].max(px), b[3].max(py)];
    }
    let [foot, tall, lean, grows] = pose.bend;
    let h = if tall > 0.0 {
        ((b[3] - foot) / tall).max(0.0)
    } else {
        0.0
    };
    let far = lean * h.powf(grows);
    let wag = (pose.wag[0] * h).abs();
    let drop = if grows > 1.01 { far.abs() * 0.14 } else { 0.0 };
    [
        b[0] + far.min(0.0) - wag + pose.push[0],
        b[1] - drop + pose.push[1],
        b[2] + far.max(0.0) + wag + pose.push[0],
        b[3] + pose.push[1],
    ]
}
