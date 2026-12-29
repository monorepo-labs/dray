//! A browser profile's face: `boring-avatars`' marble, which `ProfileAvatar.tsx`
//! draws. An SVG with a blur and an overlay blend, so it is painted here once
//! per face and held as pixels.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{El, Pixels, el};

/// Five of the bot faces' colours, the ones that read on both light and dark.
const PALETTE: [[f32; 3]; 5] = [
    [62.0, 130.0, 244.0],
    [137.0, 93.0, 243.0],
    [85.0, 181.0, 164.0],
    [233.0, 153.0, 58.0],
    [231.0, 72.0, 151.0],
];

/// The drawing's own units, and the pixels it is painted at: 3× the largest size drawn.
const BOX: f32 = 80.0;
const SIDE: usize = 96;
const BLUR: f32 = 7.0;

type Shape = &'static [[f32; 2]];

const UNDER: Shape = &[
    [32.414, 59.35],
    [50.376, 70.5],
    [72.5, 70.5],
    [72.5, -0.5],
    [33.728, -0.5],
    [26.5, 13.381],
    [45.557, 40.461],
];
const OVER: Shape = &[
    [22.216, 24.0],
    [0.0, 46.75],
    [14.108, 84.879],
    [78.0, 86.0],
    [74.919, 26.724],
    [52.541, 30.729],
    [65.513, 50.915],
    [42.163, 78.31],
    [22.215, 24.0],
];

/// `size` points square, the same for one id everywhere.
pub fn marble(id: &str, size: f32) -> El {
    thread_local!(static PAINTED: RefCell<HashMap<String, Pixels>> = RefCell::default());
    let pixels = PAINTED.with_borrow_mut(|held| {
        held.entry(id.into())
            .or_insert_with(|| Pixels::from_rgba(SIDE as u32, SIDE as u32, paint(id)))
            .clone()
    });
    el().size(size, size).radius(size / 2.0).pixels(&pixels)
}

struct Layer {
    colour: [f32; 3],
    shift: [f32; 2],
    /// Degrees.
    turn: f32,
}

/// `hashCode`: JS's 32-bit string hash, made positive.
fn hash(name: &str) -> i64 {
    let hash = name
        .encode_utf16()
        .fold(0i32, |h, unit| h.wrapping_mul(31).wrapping_add(unit as i32));
    (hash as i64).abs()
}

/// `getUnit`: `n % range`, turned negative by whether one of its digits is even.
fn unit(n: i64, range: i64, digit: u32) -> f32 {
    let value = (n % range) as f32;
    if digit > 0 && (n / 10i64.pow(digit)) % 10 % 2 == 0 {
        -value
    } else {
        value
    }
}

fn layer(hash: i64, i: i64) -> Layer {
    let n = hash * (i + 1);
    Layer {
        colour: PALETTE[((hash + i) % PALETTE.len() as i64) as usize],
        shift: [unit(n, 8, 1), unit(n, 8, 2)],
        turn: unit(n, 360, 1),
    }
}

fn paint(id: &str) -> Vec<u8> {
    let hash = hash(id);
    let [back, under, over] = [0, 1, 2].map(|i| layer(hash, i));
    // Both shapes take the third layer's scale, as the library writes it.
    let scale = 1.2 + unit(hash * 3, 4, 0) / 10.0;
    let under_at = blurred(UNDER, &under, scale);
    let over_at = blurred(OVER, &over, scale);
    let mut out = Vec::with_capacity(SIDE * SIDE * 4);
    for at in 0..SIDE * SIDE {
        for c in 0..3 {
            let base = back.colour[c] / 255.0;
            let base = base + (under.colour[c] / 255.0 - base) * under_at[at];
            let top = over.colour[c] / 255.0;
            // `mix-blend-mode: overlay`, by the shape's own coverage.
            let mixed = if base <= 0.5 {
                2.0 * base * top
            } else {
                1.0 - 2.0 * (1.0 - base) * (1.0 - top)
            };
            out.push(((base + (mixed - base) * over_at[at]) * 255.0).round() as u8);
        }
        out.push(255);
    }
    out
}

/// How much of the shape each pixel sees once blurred. Worked on a grid wide
/// enough that what lies outside the face still bleeds into it.
fn blurred(shape: Shape, layer: &Layer, scale: f32) -> Vec<f32> {
    let step = BOX / SIDE as f32;
    let sigma = BLUR * scale / step;
    let pad = (sigma * 3.0).ceil() as usize;
    let side = SIDE + pad * 2;
    let (sin, cos) = layer.turn.to_radians().sin_cos();
    let points: Vec<[f32; 2]> = shape
        .iter()
        .map(|[x, y]| {
            // `translate(…) rotate(… 40 40) scale(…)`, innermost first.
            let (x, y) = (x * scale - BOX / 2.0, y * scale - BOX / 2.0);
            [
                x * cos - y * sin + BOX / 2.0 + layer.shift[0],
                x * sin + y * cos + BOX / 2.0 + layer.shift[1],
            ]
        })
        .collect();
    let at = |i: usize| (i as f32 - pad as f32 + 0.5) * step;
    let grid: Vec<f32> = (0..side * side)
        .map(|i| inside(&points, at(i % side), at(i / side)) as u8 as f32)
        .collect();
    let kernel: Vec<f32> = (0..=pad)
        .map(|d| (-((d * d) as f32) / (2.0 * sigma * sigma)).exp())
        .collect();
    let total = kernel[0] + 2.0 * kernel[1..].iter().sum::<f32>();
    let smear = |grid: &[f32], along: usize, across: usize| -> Vec<f32> {
        let mut out = vec![0.0; side * side];
        for line in 0..side {
            for i in 0..side {
                let from = i.saturating_sub(pad);
                let sum: f32 = (from..=(i + pad).min(side - 1))
                    .map(|j| grid[line * across + j * along] * kernel[i.abs_diff(j)])
                    .sum();
                out[line * across + i * along] = sum / total;
            }
        }
        out
    };
    let grid = smear(&smear(&grid, 1, side), side, 1);
    (0..SIDE * SIDE)
        .map(|i| grid[(i / SIDE + pad) * side + i % SIDE + pad])
        .collect()
}

/// Nonzero winding, SVG's default.
fn inside(points: &[[f32; 2]], x: f32, y: f32) -> bool {
    let mut winding = 0;
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let side = (b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1]);
        if a[1] <= y && b[1] > y && side > 0.0 {
            winding += 1;
        } else if a[1] > y && b[1] <= y && side < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `boring-avatars`' own `hashCode` and `getUnit`, run over the same ids.
    #[test]
    fn an_id_places_its_layers_as_the_library_does() {
        for (id, h, colour, shift, turn) in PLACED {
            let l = layer(hash(id), 1);
            assert_eq!(hash(id), h, "{id}");
            assert_eq!((l.colour, l.shift, l.turn), (PALETTE[colour], shift, turn), "{id}");
        }
    }

    #[test]
    fn a_face_is_opaque_and_its_own() {
        let (a, b) = (paint("default"), paint("work"));
        assert_eq!(a.len(), SIDE * SIDE * 4);
        assert!(a.chunks(4).all(|p| p[3] == 255));
        assert_ne!(a, b);
    }

    const PLACED: [(&str, i64, usize, [f32; 2], f32); 3] = [
        ("default", 1_544_803_905, 1, [2.0, -2.0], 330.0),
        ("work", 3_655_441, 2, [-2.0, -2.0], -2.0),
        (
            "0197f3c2-51aa-7c30-9f0e-2a4d8e61b7c5",
            988_480_660,
            1,
            [0.0, 0.0],
            -80.0,
        ),
    ];
}
