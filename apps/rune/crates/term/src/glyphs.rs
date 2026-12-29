//! Block, box drawing and Powerline characters, drawn to fill their cell rather
//! than set in type. The tables and how they are drawn are xterm.js's
//! `CustomGlyphs.ts` (MIT), to the pixel.

use rune::{Color, LineCap, LineJoin, Path, Shape, StrokeStyle};

/// A cell in device pixels, and what a device pixel is worth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub x: f32,
    pub w: f32,
    pub h: f32,
    pub scale: f32,
}

/// `c` is drawn here and not by the font.
pub fn is_custom(c: char) -> bool {
    find(BLOCKS, c, |e| e.0).is_some()
        || shade(c).is_some()
        || find(BOXES, c, |e| e.0).is_some()
        || find(POWERLINE, c, |e| e.0).is_some()
}

/// Characters whose ink is taken for background: their colour turns with the
/// selection, as xterm's `treatGlyphAsBackgroundColor` has it.
pub fn is_background(c: char) -> bool {
    matches!(c, '\u{e0a4}'..='\u{e0d6}' | '\u{2500}'..='\u{259f}')
}

/// A box from corner to corner, its edges fainter where they cover part of a pixel.
fn soft(mut shape: Shape, cell: Cell, [x, y, to_x, to_y]: [f32; 4], color: Color) -> Shape {
    let cuts = |from: f32, to: f32| {
        let (first, last) = (from.ceil(), to.floor());
        let whole = |a: f32, b: f32| (a.floor(), b.ceil(), b - a);
        [
            whole(from, first.min(to)),
            (first, last, 1.0),
            whole(last.max(first), to),
        ]
    };
    for (top, bottom, down) in cuts(y, to_y) {
        for (left, right, across) in cuts(x, to_x) {
            if right > left && bottom > top && down * across > 0.0 {
                let part = cell.points([left, top, right - left, bottom - top]);
                shape = shape.rect(part, color.alpha(color.a * down * across));
            }
        }
    }
    shape
}

/// Adds `c` to `shape` in points, whose top is the row's. Nothing for a character of the font's.
pub fn draw(shape: Shape, c: char, cell: Cell, font_size: f32, color: Color) -> Shape {
    if let Some((_, boxes)) = find(BLOCKS, c, |e| e.0) {
        let (w, h) = (cell.w / 8.0, cell.h / 8.0);
        return boxes.iter().fold(shape, |shape, &[x, y, bw, bh]| {
            let (x, y) = (x as f32 * w, y as f32 * h);
            soft(shape, cell, [x, y, x + bw as f32 * w, y + bh as f32 * h], color)
        });
    }
    if let Some(pattern) = shade(c) {
        return speckle(shape, pattern, cell, color);
    }
    if let Some((_, thin, thick)) = find(BOXES, c, |e| e.0) {
        let style = StrokeStyle::new()
            .with_cap(LineCap::Butt)
            .with_join(LineJoin::Miter)
            .with_miter_limit(10.0);
        return [(thin, 1.0), (thick, 3.0)]
            .into_iter()
            .fold(shape, |shape, (d, width)| {
                let path = trace(d, cell, true, 0.0, 0.0);
                shape.stroke_path_styled(&path, width, &style, color)
            });
    }
    if let Some(&(_, d, stroked, left, right)) = find(POWERLINE, c, |e| e.0) {
        let line = font_size / 12.0;
        let path = trace(d, cell, false, left * line / 2.0, right * line / 2.0);
        let bounds = cell.points([0.0, 0.0, cell.w, cell.h]);
        let mut clipped = Path::new();
        for sub in &path.subpaths {
            let whole = match stroked {
                true => outline(&sub.points, line),
                false => sub.points.clone(),
            };
            let kept = clip(whole, bounds);
            if kept.len() > 2 {
                clipped = clipped.polygon(kept);
            }
        }
        return shape.fill_path(&clipped, color);
    }
    shape
}

impl Cell {
    fn points(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        [
            (self.x + x) / self.scale,
            y / self.scale,
            w / self.scale,
            h / self.scale,
        ]
    }
}

fn find<T>(table: &'static [T], c: char, key: impl Fn(&T) -> char) -> Option<&'static T> {
    table.binary_search_by_key(&c, key).ok().map(|i| &table[i])
}

/// The pixels each shade repeats, a bit a column from the left.
fn shade(c: char) -> Option<&'static [&'static [bool]]> {
    const O: bool = false;
    const I: bool = true;
    Some(match c {
        '░' => &[&[I, O, O, O], &[O, O, O, O], &[O, O, I, O], &[O, O, O, O]],
        '▒' => &[&[I, O], &[O, O], &[O, I], &[O, O]],
        '▓' => &[&[O, I], &[I, I], &[I, O], &[I, I]],
        _ => return None,
    })
}

fn speckle(mut shape: Shape, pattern: &[&[bool]], cell: Cell, color: Color) -> Shape {
    let (w, h) = (cell.w as usize, cell.h as usize);
    for y in 0..h {
        let row = pattern[y % pattern.len()];
        let mut x = 0;
        while x < w {
            let run = (x..w).take_while(|x| row[x % row.len()]).count();
            if run > 0 {
                shape = shape.rect(cell.points([x as f32, y as f32, run as f32, 1.0]), color);
            }
            x += run.max(1);
        }
    }
    shape
}

/// A table's path laid over `cell`, in points. `snap` sets it on the pixel grid.
fn trace(d: &str, cell: Cell, snap: bool, left: f32, right: f32) -> Path {
    let xp = 0.15;
    let yp = 0.15 / cell.h * cell.w;
    let number = |s: &str| match s {
        "W" => 0.5 - xp,
        "X" => 0.5 + xp,
        "Y" => 0.5 - yp,
        "Z" => 0.5 + yp,
        "E" => 0.5 + yp / 0.15 * 0.5,
        "F" => 0.5 - yp / 0.15 * 0.5,
        s => s.parse().unwrap_or(0.0),
    };
    let place = |v: f32, size: f32| match snap && v != 0.0 {
        // JavaScript's `Math.round`, whose halves go up.
        true => ((v + 1.0).floor() - 0.5).clamp(0.0, size),
        false => v,
    };
    let mut path = Path::new();
    for step in d.split(' ').filter(|s| !s.is_empty()) {
        let at: Vec<[f32; 2]> = step[1..]
            .split(',')
            .map(number)
            .collect::<Vec<_>>()
            .as_chunks()
            .0
            .iter()
            .map(|p: &[f32; 2]| {
                let x = p[0] * (cell.w - (left + right) * cell.scale);
                let x = place(x, cell.w) + cell.x + left * cell.scale;
                [x / cell.scale, place(p[1] * cell.h, cell.h) / cell.scale]
            })
            .collect();
        path = match (&step[..1], &at[..]) {
            ("M", [p]) => path.move_to(*p),
            ("L", [p]) => path.line_to(*p),
            ("C", [a, b, p]) => path.cubic_to(*a, *b, *p),
            _ => path,
        };
    }
    path
}

/// The edge of a mitred, butt-ended line along `points`.
pub fn outline(points: &[[f32; 2]], width: f32) -> Vec<[f32; 2]> {
    let normal = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy).max(f32::EPSILON);
        [-dy / len, dx / len]
    };
    let last = points.len().saturating_sub(1);
    let mut near = Vec::with_capacity(points.len());
    let mut far = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        let before = (i > 0).then(|| normal(points[i - 1], *p));
        let after = (i < last).then(|| normal(*p, points[i + 1]));
        let a = before.or(after).unwrap_or([0.0, 0.0]);
        let b = after.or(before).unwrap_or([0.0, 0.0]);
        let sum = [a[0] + b[0], a[1] + b[1]];
        let grow = width / (sum[0] * a[0] + sum[1] * a[1]).max(0.1);
        near.push([p[0] + sum[0] * grow / 2.0, p[1] + sum[1] * grow / 2.0]);
        far.push([p[0] - sum[0] * grow / 2.0, p[1] - sum[1] * grow / 2.0]);
    }
    near.extend(far.into_iter().rev());
    near
}

/// `polygon` cut to `[x, y, w, h]`. Rune's shapes have no clip of their own.
pub fn clip(mut polygon: Vec<[f32; 2]>, [x, y, w, h]: [f32; 4]) -> Vec<[f32; 2]> {
    for (axis, edge, keep_above) in [(0, x, true), (0, x + w, false), (1, y, true), (1, y + h, false)] {
        let inside = |p: &[f32; 2]| match keep_above {
            true => p[axis] >= edge,
            false => p[axis] <= edge,
        };
        let mut kept = Vec::with_capacity(polygon.len() + 2);
        for (i, p) in polygon.iter().enumerate() {
            let from = polygon[(i + polygon.len() - 1) % polygon.len()];
            if inside(p) != inside(&from) {
                let t = (edge - from[axis]) / (p[axis] - from[axis]);
                let mut cut = [from[0] + (p[0] - from[0]) * t, from[1] + (p[1] - from[1]) * t];
                cut[axis] = edge;
                kept.push(cut);
            }
            if inside(p) {
                kept.push(*p);
            }
        }
        polygon = kept;
    }
    polygon
}

/// Eighths of the cell each block element fills: x, y, width, height.
#[rustfmt::skip]
static BLOCKS: &[(char, &[[u8; 4]])] = &[
    ('\u{2580}', &[[0, 0, 8, 4]]),
    ('\u{2581}', &[[0, 7, 8, 1]]),
    ('\u{2582}', &[[0, 6, 8, 2]]),
    ('\u{2583}', &[[0, 5, 8, 3]]),
    ('\u{2584}', &[[0, 4, 8, 4]]),
    ('\u{2585}', &[[0, 3, 8, 5]]),
    ('\u{2586}', &[[0, 2, 8, 6]]),
    ('\u{2587}', &[[0, 1, 8, 7]]),
    ('\u{2588}', &[[0, 0, 8, 8]]),
    ('\u{2589}', &[[0, 0, 7, 8]]),
    ('\u{258a}', &[[0, 0, 6, 8]]),
    ('\u{258b}', &[[0, 0, 5, 8]]),
    ('\u{258c}', &[[0, 0, 4, 8]]),
    ('\u{258d}', &[[0, 0, 3, 8]]),
    ('\u{258e}', &[[0, 0, 2, 8]]),
    ('\u{258f}', &[[0, 0, 1, 8]]),
    ('\u{2590}', &[[4, 0, 4, 8]]),
    ('\u{2594}', &[[0, 0, 8, 1]]),
    ('\u{2595}', &[[7, 0, 1, 8]]),
    ('\u{2596}', &[[0, 4, 4, 4]]),
    ('\u{2597}', &[[4, 4, 4, 4]]),
    ('\u{2598}', &[[0, 0, 4, 4]]),
    ('\u{2599}', &[[0, 0, 4, 8], [0, 4, 8, 4]]),
    ('\u{259a}', &[[0, 0, 4, 4], [4, 4, 4, 4]]),
    ('\u{259b}', &[[0, 0, 4, 8], [4, 0, 4, 4]]),
    ('\u{259c}', &[[0, 0, 8, 4], [4, 0, 4, 8]]),
    ('\u{259d}', &[[4, 0, 4, 4]]),
    ('\u{259e}', &[[4, 0, 4, 4], [0, 4, 4, 4]]),
    ('\u{259f}', &[[4, 0, 4, 8], [0, 4, 8, 4]]),
    ('\u{1fb70}', &[[1, 0, 1, 8]]),
    ('\u{1fb71}', &[[2, 0, 1, 8]]),
    ('\u{1fb72}', &[[3, 0, 1, 8]]),
    ('\u{1fb73}', &[[4, 0, 1, 8]]),
    ('\u{1fb74}', &[[5, 0, 1, 8]]),
    ('\u{1fb75}', &[[6, 0, 1, 8]]),
    ('\u{1fb76}', &[[0, 1, 8, 1]]),
    ('\u{1fb77}', &[[0, 2, 8, 1]]),
    ('\u{1fb78}', &[[0, 3, 8, 1]]),
    ('\u{1fb79}', &[[0, 4, 8, 1]]),
    ('\u{1fb7a}', &[[0, 5, 8, 1]]),
    ('\u{1fb7b}', &[[0, 6, 8, 1]]),
    ('\u{1fb7c}', &[[0, 0, 1, 8], [0, 7, 8, 1]]),
    ('\u{1fb7d}', &[[0, 0, 1, 8], [0, 0, 8, 1]]),
    ('\u{1fb7e}', &[[7, 0, 1, 8], [0, 0, 8, 1]]),
    ('\u{1fb7f}', &[[7, 0, 1, 8], [0, 7, 8, 1]]),
    ('\u{1fb80}', &[[0, 0, 8, 1], [0, 7, 8, 1]]),
    ('\u{1fb81}', &[[0, 0, 8, 1], [0, 2, 8, 1], [0, 4, 8, 1], [0, 7, 8, 1]]),
    ('\u{1fb82}', &[[0, 0, 8, 2]]),
    ('\u{1fb83}', &[[0, 0, 8, 3]]),
    ('\u{1fb84}', &[[0, 0, 8, 5]]),
    ('\u{1fb85}', &[[0, 0, 8, 6]]),
    ('\u{1fb86}', &[[0, 0, 8, 7]]),
    ('\u{1fb87}', &[[6, 0, 2, 8]]),
    ('\u{1fb88}', &[[5, 0, 3, 8]]),
    ('\u{1fb89}', &[[3, 0, 5, 8]]),
    ('\u{1fb8a}', &[[2, 0, 6, 8]]),
    ('\u{1fb8b}', &[[1, 0, 7, 8]]),
    ('\u{1fb95}', &[[0, 0, 2, 2], [4, 0, 2, 2], [2, 2, 2, 2], [6, 2, 2, 2], [0, 4, 2, 2], [4, 4, 2, 2], [2, 6, 2, 2], [6, 6, 2, 2]]),
    ('\u{1fb96}', &[[2, 0, 2, 2], [6, 0, 2, 2], [0, 2, 2, 2], [4, 2, 2, 2], [2, 4, 2, 2], [6, 4, 2, 2], [0, 6, 2, 2], [4, 6, 2, 2]]),
    ('\u{1fb97}', &[[0, 2, 8, 2], [0, 6, 8, 2]]),
];

/// The strokes of each box drawing character: its thin ones, then its thick ones.
#[rustfmt::skip]
static BOXES: &[(char, &str, &str)] = &[
    ('\u{2500}', "M0,.5 L1,.5", ""),
    ('\u{2501}', "", "M0,.5 L1,.5"),
    ('\u{2502}', "M.5,0 L.5,1", ""),
    ('\u{2503}', "", "M.5,0 L.5,1"),
    ('\u{2504}', "M.0667,.5 L.2667,.5 M.4,.5 L.6,.5 M.7333,.5 L.9333,.5", ""),
    ('\u{2505}', "", "M.0667,.5 L.2667,.5 M.4,.5 L.6,.5 M.7333,.5 L.9333,.5"),
    ('\u{2506}', "M.5,.0667 L.5,.2667 M.5,.4 L.5,.6 M.5,.7333 L.5,.9333", ""),
    ('\u{2507}', "", "M.5,.0667 L.5,.2667 M.5,.4 L.5,.6 M.5,.7333 L.5,.9333"),
    ('\u{2508}', "M.05,.5 L.2,.5 M.3,.5 L.45,.5 M.55,.5 L.7,.5 M.8,.5 L.95,.5", ""),
    ('\u{2509}', "", "M.05,.5 L.2,.5 M.3,.5 L.45,.5 M.55,.5 L.7,.5 M.8,.5 L.95,.5"),
    ('\u{250a}', "M.5,.05 L.5,.2 M.5,.3 L.5,.45 L.5,.55 M.5,.7 L.5,.95", ""),
    ('\u{250b}', "", "M.5,.05 L.5,.2 M.5,.3 L.5,.45 L.5,.55 M.5,.7 L.5,.95"),
    ('\u{250c}', "M0.5,1 L.5,.5 L1,.5", ""),
    ('\u{250d}', "M.5,.5 L.5,1", "M.5,.5 L1,.5"),
    ('\u{250e}', "M.5,.5 L1,.5", "M.5,.5 L.5,1"),
    ('\u{250f}', "", "M0.5,1 L.5,.5 L1,.5"),
    ('\u{2510}', "M0,.5 L.5,.5 L.5,1", ""),
    ('\u{2511}', "M.5,.5 L.5,1", "M.5,.5 L0,.5"),
    ('\u{2512}', "M.5,.5 L0,.5", "M.5,.5 L.5,1"),
    ('\u{2513}', "", "M0,.5 L.5,.5 L.5,1"),
    ('\u{2514}', "M.5,0 L.5,.5 L1,.5", ""),
    ('\u{2515}', "M.5,.5 L.5,0", "M.5,.5 L1,.5"),
    ('\u{2516}', "M.5,.5 L1,.5", "M.5,.5 L.5,0"),
    ('\u{2517}', "", "M.5,0 L.5,.5 L1,.5"),
    ('\u{2518}', "M.5,0 L.5,.5 L0,.5", ""),
    ('\u{2519}', "M.5,.5 L.5,0", "M.5,.5 L0,.5"),
    ('\u{251a}', "M.5,.5 L0,.5", "M.5,.5 L.5,0"),
    ('\u{251b}', "", "M.5,0 L.5,.5 L0,.5"),
    ('\u{251c}', "M.5,0 L.5,1 M.5,.5 L1,.5", ""),
    ('\u{251d}', "M.5,0 L.5,1", "M.5,.5 L1,.5"),
    ('\u{251e}', "M0.5,1 L.5,.5 L1,.5", "M.5,.5 L.5,0"),
    ('\u{251f}', "M.5,0 L.5,.5 L1,.5", "M.5,.5 L.5,1"),
    ('\u{2520}', "M.5,.5 L1,.5", "M.5,0 L.5,1"),
    ('\u{2521}', "M.5,.5 L.5,1", "M.5,0 L.5,.5 L1,.5"),
    ('\u{2522}', "M.5,.5 L.5,0", "M0.5,1 L.5,.5 L1,.5"),
    ('\u{2523}', "", "M.5,0 L.5,1 M.5,.5 L1,.5"),
    ('\u{2524}', "M.5,0 L.5,1 M.5,.5 L0,.5", ""),
    ('\u{2525}', "M.5,0 L.5,1", "M.5,.5 L0,.5"),
    ('\u{2526}', "M0,.5 L.5,.5 L.5,1", "M.5,.5 L.5,0"),
    ('\u{2527}', "M.5,0 L.5,.5 L0,.5", "M.5,.5 L.5,1"),
    ('\u{2528}', "M.5,.5 L0,.5", "M.5,0 L.5,1"),
    ('\u{2529}', "M.5,.5 L.5,1", "M.5,0 L.5,.5 L0,.5"),
    ('\u{252a}', "M.5,.5 L.5,0", "M0,.5 L.5,.5 L.5,1"),
    ('\u{252b}', "", "M.5,0 L.5,1 M.5,.5 L0,.5"),
    ('\u{252c}', "M0,.5 L1,.5 M.5,.5 L.5,1", ""),
    ('\u{252d}', "M0.5,1 L.5,.5 L1,.5", "M.5,.5 L0,.5"),
    ('\u{252e}', "M0,.5 L.5,.5 L.5,1", "M.5,.5 L1,.5"),
    ('\u{252f}', "M.5,.5 L.5,1", "M0,.5 L1,.5"),
    ('\u{2530}', "M0,.5 L1,.5", "M.5,.5 L.5,1"),
    ('\u{2531}', "M.5,.5 L1,.5", "M0,.5 L.5,.5 L.5,1"),
    ('\u{2532}', "M.5,.5 L0,.5", "M0.5,1 L.5,.5 L1,.5"),
    ('\u{2533}', "", "M0,.5 L1,.5 M.5,.5 L.5,1"),
    ('\u{2534}', "M0,.5 L1,.5 M.5,.5 L.5,0", ""),
    ('\u{2535}', "M.5,0 L.5,.5 L1,.5", "M.5,.5 L0,.5"),
    ('\u{2536}', "M.5,0 L.5,.5 L0,.5", "M.5,.5 L1,.5"),
    ('\u{2537}', "M.5,.5 L.5,0", "M0,.5 L1,.5"),
    ('\u{2538}', "M0,.5 L1,.5", "M.5,.5 L.5,0"),
    ('\u{2539}', "M.5,.5 L1,.5", "M.5,0 L.5,.5 L0,.5"),
    ('\u{253a}', "M.5,.5 L0,.5", "M.5,0 L.5,.5 L1,.5"),
    ('\u{253b}', "", "M0,.5 L1,.5 M.5,.5 L.5,0"),
    ('\u{253c}', "M0,.5 L1,.5 M.5,0 L.5,1", ""),
    ('\u{253d}', "M.5,0 L.5,1 M.5,.5 L1,.5", "M.5,.5 L0,.5"),
    ('\u{253e}', "M.5,0 L.5,1 M.5,.5 L0,.5", "M.5,.5 L1,.5"),
    ('\u{253f}', "M.5,0 L.5,1", "M0,.5 L1,.5"),
    ('\u{2540}', "M0,.5 L1,.5 M.5,.5 L.5,1", "M.5,.5 L.5,0"),
    ('\u{2541}', "M.5,.5 L.5,0 M0,.5 L1,.5", "M.5,.5 L.5,1"),
    ('\u{2542}', "M0,.5 L1,.5", "M.5,0 L.5,1"),
    ('\u{2543}', "M0.5,1 L.5,.5 L1,.5", "M.5,0 L.5,.5 L0,.5"),
    ('\u{2544}', "M0,.5 L.5,.5 L.5,1", "M.5,0 L.5,.5 L1,.5"),
    ('\u{2545}', "M.5,0 L.5,.5 L1,.5", "M0,.5 L.5,.5 L.5,1"),
    ('\u{2546}', "M.5,0 L.5,.5 L0,.5", "M0.5,1 L.5,.5 L1,.5"),
    ('\u{2547}', "M.5,.5 L.5,1", "M.5,.5 L.5,0 M0,.5 L1,.5"),
    ('\u{2548}', "M.5,.5 L.5,0", "M0,.5 L1,.5 M.5,.5 L.5,1"),
    ('\u{2549}', "M.5,.5 L1,.5", "M.5,0 L.5,1 M.5,.5 L0,.5"),
    ('\u{254a}', "M.5,.5 L0,.5", "M.5,0 L.5,1 M.5,.5 L1,.5"),
    ('\u{254b}', "", "M0,.5 L1,.5 M.5,0 L.5,1"),
    ('\u{254c}', "M.1,.5 L.4,.5 M.6,.5 L.9,.5", ""),
    ('\u{254d}', "", "M.1,.5 L.4,.5 M.6,.5 L.9,.5"),
    ('\u{254e}', "M.5,.1 L.5,.4 M.5,.6 L.5,.9", ""),
    ('\u{254f}', "", "M.5,.1 L.5,.4 M.5,.6 L.5,.9"),
    ('\u{2550}', "M0,Y L1,Y M0,Z L1,Z", ""),
    ('\u{2551}', "MW,0 LW,1 MX,0 LX,1", ""),
    ('\u{2552}', "M.5,1 L.5,Y L1,Y M.5,Z L1,Z", ""),
    ('\u{2553}', "MW,1 LW,.5 L1,.5 MX,.5 LX,1", ""),
    ('\u{2554}', "M1,Y LW,Y LW,1 M1,Z LX,Z LX,1", ""),
    ('\u{2555}', "M0,Y L.5,Y L.5,1 M0,Z L.5,Z", ""),
    ('\u{2556}', "MX,1 LX,.5 L0,.5 MW,.5 LW,1", ""),
    ('\u{2557}', "M0,Z LW,Z LW,1 M0,Y LX,Y LX,1", ""),
    ('\u{2558}', "M.5,0 L.5,Z L1,Z M.5,Y L1,Y", ""),
    ('\u{2559}', "M1,.5 LW,.5 LW,0 MX,.5 LX,0", ""),
    ('\u{255a}', "M1,Y LX,Y LX,0 M1,Z LW,Z LW,0", ""),
    ('\u{255b}', "M0,Z L.5,Z L.5,0 M0,Y L.5,Y", ""),
    ('\u{255c}', "M0,.5 LX,.5 LX,0 MW,.5 LW,0", ""),
    ('\u{255d}', "M0,Y LW,Y LW,0 M0,Z LX,Z LX,0", ""),
    ('\u{255e}', "M.5,0 L.5,1 M.5,Y L1,Y M.5,Z L1,Z", ""),
    ('\u{255f}', "MW,0 LW,1 MX,0 LX,1 MX,.5 L1,.5", ""),
    ('\u{2560}', "MW,0 LW,1 M1,Z LX,Z LX,1 M1,Y LX,Y LX,0", ""),
    ('\u{2561}', "M.5,0 L.5,1 M0,Y L.5,Y M0,Z L.5,Z", ""),
    ('\u{2562}', "M0,.5 LW,.5 MW,0 LW,1 MX,0 LX,1", ""),
    ('\u{2563}', "MX,0 LX,1 M0,Z LW,Z LW,1 M0,Y LW,Y LW,0", ""),
    ('\u{2564}', "M0,Y L1,Y M0,Z L1,Z M.5,Z L.5,1", ""),
    ('\u{2565}', "M0,.5 L1,.5 MW,.5 LW,1 MX,.5 LX,1", ""),
    ('\u{2566}', "M0,Y L1,Y M0,Z LW,Z LW,1 M1,Z LX,Z LX,1", ""),
    ('\u{2567}', "M.5,0 L.5,Y M0,Y L1,Y M0,Z L1,Z", ""),
    ('\u{2568}', "M0,.5 L1,.5 MW,.5 LW,0 MX,.5 LX,0", ""),
    ('\u{2569}', "M0,Z L1,Z M0,Y LW,Y LW,0 M1,Y LX,Y LX,0", ""),
    ('\u{256a}', "M.5,0 L.5,1 M0,Y L1,Y M0,Z L1,Z", ""),
    ('\u{256b}', "M0,.5 L1,.5 MW,0 LW,1 MX,0 LX,1", ""),
    ('\u{256c}', "M0,Z LW,Z LW,1 M1,Z LX,Z LX,1 M0,Y LW,Y LW,0 M1,Y LX,Y LX,0", ""),
    ('\u{256d}', "M.5,1 L.5,E C.5,E,.5,.5,1,.5", ""),
    ('\u{256e}', "M.5,1 L.5,E C.5,E,.5,.5,0,.5", ""),
    ('\u{256f}', "M.5,0 L.5,F C.5,F,.5,.5,0,.5", ""),
    ('\u{2570}', "M.5,0 L.5,F C.5,F,.5,.5,1,.5", ""),
    ('\u{2571}', "M1,0 L0,1", ""),
    ('\u{2572}', "M0,0 L1,1", ""),
    ('\u{2573}', "M1,0 L0,1 M0,0 L1,1", ""),
    ('\u{2574}', "M.5,.5 L0,.5", ""),
    ('\u{2575}', "M.5,.5 L.5,0", ""),
    ('\u{2576}', "M.5,.5 L1,.5", ""),
    ('\u{2577}', "M.5,.5 L.5,1", ""),
    ('\u{2578}', "", "M.5,.5 L0,.5"),
    ('\u{2579}', "", "M.5,.5 L.5,0"),
    ('\u{257a}', "", "M.5,.5 L1,.5"),
    ('\u{257b}', "", "M.5,.5 L.5,1"),
    ('\u{257c}', "M.5,.5 L0,.5", "M.5,.5 L1,.5"),
    ('\u{257d}', "M.5,.5 L.5,0", "M.5,.5 L.5,1"),
    ('\u{257e}', "M.5,.5 L1,.5", "M.5,.5 L0,.5"),
    ('\u{257f}', "M.5,.5 L.5,1", "M.5,.5 L.5,0"),
];

/// Powerline symbols: path, stroked rather than filled, left and right padding.
#[rustfmt::skip]
static POWERLINE: &[(char, &str, bool, f32, f32)] = &[
    ('\u{e0a0}', "M.3,1 L.03,1 L.03,.88 C.03,.82,.06,.78,.11,.73 C.15,.7,.2,.68,.28,.65 L.43,.6 C.49,.58,.53,.56,.56,.53 C.59,.5,.6,.47,.6,.43 L.6,.27 L.4,.27 L.69,.1 L.98,.27 L.78,.27 L.78,.46 C.78,.52,.76,.56,.72,.61 C.68,.66,.63,.67,.56,.7 L.48,.72 C.42,.74,.38,.76,.35,.78 C.32,.8,.31,.84,.31,.88 L.31,1 M.3,.5 L.03,.59 L.03,.09 L.3,.09 L.3,.655", false, 0.0, 0.0),
    ('\u{e0a1}', "M.7,.4 L.7,.47 L.2,.47 L.2,.03 L.355,.03 L.355,.4 L.705,.4 M.7,.5 L.86,.5 L.86,.95 L.69,.95 L.44,.66 L.46,.86 L.46,.95 L.3,.95 L.3,.49 L.46,.49 L.71,.78 L.69,.565 L.69,.5", false, 0.0, 0.0),
    ('\u{e0a2}', "M.25,.94 C.16,.94,.11,.92,.11,.87 L.11,.53 C.11,.48,.15,.455,.23,.45 L.23,.3 C.23,.25,.26,.22,.31,.19 C.36,.16,.43,.15,.51,.15 C.59,.15,.66,.16,.71,.19 C.77,.22,.79,.26,.79,.3 L.79,.45 C.87,.45,.91,.48,.91,.53 L.91,.87 C.91,.92,.86,.94,.77,.94 L.24,.94 M.53,.2 C.49,.2,.45,.21,.42,.23 C.39,.25,.38,.27,.38,.3 L.38,.45 L.68,.45 L.68,.3 C.68,.27,.67,.25,.64,.23 C.61,.21,.58,.2,.53,.2 M.58,.82 L.58,.66 C.63,.65,.65,.63,.65,.6 C.65,.58,.64,.57,.61,.56 C.58,.55,.56,.54,.52,.54 C.48,.54,.46,.55,.43,.56 C.4,.57,.39,.59,.39,.6 C.39,.63,.41,.64,.46,.66 L.46,.82 L.57,.82", false, 0.0, 0.0),
    ('\u{e0b0}', "M0,0 L1,.5 L0,1", false, 0.0, 2.0),
    ('\u{e0b1}', "M-1,-.5 L1,.5 L-1,1.5", true, 1.0, 1.0),
    ('\u{e0b2}', "M1,0 L0,.5 L1,1", false, 2.0, 0.0),
    ('\u{e0b3}', "M2,-.5 L0,.5 L2,1.5", true, 1.0, 1.0),
    ('\u{e0b4}', "M0,0 L0,1 C0.552,1,1,0.776,1,.5 C1,0.224,0.552,0,0,0", false, 0.0, 1.0),
    ('\u{e0b5}', "M.2,1 C.422,1,.8,.826,.78,.5 C.8,.174,0.422,0,.2,0", true, 0.0, 1.0),
    ('\u{e0b6}', "M1,0 L1,1 C0.448,1,0,0.776,0,.5 C0,0.224,0.448,0,1,0", false, 1.0, 0.0),
    ('\u{e0b7}', "M.8,1 C0.578,1,0.2,.826,.22,.5 C0.2,0.174,0.578,0,0.8,0", true, 1.0, 0.0),
    ('\u{e0b8}', "M-.5,-.5 L1.5,1.5 L-.5,1.5", false, 0.0, 0.0),
    ('\u{e0b9}', "M-.5,-.5 L1.5,1.5", true, 1.0, 1.0),
    ('\u{e0ba}', "M1.5,-.5 L-.5,1.5 L1.5,1.5", false, 0.0, 0.0),
    ('\u{e0bb}', "M1.5,-.5 L-.5,1.5", true, 1.0, 1.0),
    ('\u{e0bc}', "M1.5,-.5 L-.5,1.5 L-.5,-.5", false, 0.0, 0.0),
    ('\u{e0bd}', "M1.5,-.5 L-.5,1.5", true, 1.0, 1.0),
    ('\u{e0be}', "M-.5,-.5 L1.5,1.5 L1.5,-.5", false, 0.0, 0.0),
    ('\u{e0bf}', "M-.5,-.5 L1.5,1.5", true, 1.0, 1.0),
];

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: Cell = Cell {
        x: 0.0,
        w: 7.0,
        h: 19.0,
        scale: 1.0,
    };

    #[test]
    fn tables_are_sorted_and_whole() {
        assert!(BLOCKS.is_sorted_by_key(|e| e.0));
        assert!(BOXES.is_sorted_by_key(|e| e.0));
        assert!(POWERLINE.is_sorted_by_key(|e| e.0));
        for c in ('\u{2500}'..='\u{259f}').chain('\u{e0b0}'..='\u{e0bf}') {
            assert!(is_custom(c), "{c:?}");
        }
        for c in ['a', '❯', ' ', '\u{e0a3}', '●'] {
            assert!(!is_custom(c), "{c:?}");
        }
    }

    #[test]
    fn lines_sit_on_the_pixel_grid() {
        let path = trace("M.5,0 L.5,1", CELL, true, 0.0, 0.0);
        assert_eq!(path.subpaths[0].points, [[3.5, 0.0], [3.5, 19.0]]);
        let path = trace("M0,.5 L1,.5", CELL, true, 0.0, 0.0);
        assert_eq!(path.subpaths[0].points, [[0.0, 9.5], [7.0, 9.5]]);
        let twice = Cell {
            w: 14.0,
            h: 38.0,
            scale: 2.0,
            ..CELL
        };
        let path = trace("M.5,0 L.5,1", twice, true, 0.0, 0.0);
        assert_eq!(path.subpaths[0].points, [[3.75, 0.0], [3.75, 19.0]]);
    }

    #[test]
    fn powerline_never_leaves_its_cell() {
        for (c, ..) in POWERLINE {
            let shape = draw(Shape::new(), *c, CELL, 12.0, Color::WHITE);
            assert!(!shape.is_empty(), "{c:?}");
        }
        let cut = clip(vec![[-3.0, -9.0], [10.0, 28.0], [-3.0, 28.0]], [0.0, 0.0, 7.0, 19.0]);
        assert!(
            cut.iter()
                .all(|p| (0.0..=7.0).contains(&p[0]) && (0.0..=19.0).contains(&p[1]))
        );
    }

    #[test]
    fn an_outline_is_as_wide_as_its_line() {
        let edge = outline(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], 2.0);
        assert_eq!(edge.len(), 6);
        assert_eq!(edge[0], [0.0, 1.0]);
        assert_eq!(edge[1], [9.0, 1.0]);
        assert_eq!(edge[4], [11.0, -1.0]);
    }
}
