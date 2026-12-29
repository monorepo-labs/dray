//! The ice itself (`rime.ts`'s tile): fine needles crossing at 60°, as ice does.
//! It holds how bright every spot is and when it froze, so melting and freezing
//! are one comparison where it is drawn.

use std::f64::consts::PI;
use std::sync::OnceLock;

/// The tile the needles are strewn over, in points, and its px to a point.
const TILE: f64 = 512.0;
pub const FINE: usize = 2;
/// Crystals on the tile.
const NEEDLES: usize = 110_000;
/// Only the corner is ever drawn, so only that much of the tile is made, in px.
pub const WIDE: usize = 340 * FINE;
pub const HIGH: usize = 260 * FINE;

fn hash(i: i32, j: i32, k: i32) -> f64 {
    let mut h = i.wrapping_mul(374_761_393) ^ j.wrapping_mul(668_265_263) ^ k.wrapping_mul(2_147_483_647);
    h = (h ^ (h as u32 >> 13) as i32).wrapping_mul(1_274_126_177);
    f64::from((h ^ (h as u32 >> 16) as i32) as u32) / 4_294_967_296.0
}

pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn noise(x: f64, y: f64, k: i32) -> f64 {
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (smooth(0.0, 1.0, x - x.floor()), smooth(0.0, 1.0, y - y.floor()));
    let a = hash(i, j, k) + (hash(i + 1, j, k) - hash(i, j, k)) * u;
    let b = hash(i, j + 1, k) + (hash(i + 1, j + 1, k) - hash(i, j + 1, k)) * u;
    a + (b - a) * v
}

/// How bright a spot is and when it froze, both 0 to 1.
pub type Spot = [f32; 2];

/// Makes the corner of the tile, once a run. It takes a moment, so it is only
/// ever asked for off the window's own thread.
pub fn tile() -> &'static [Spot] {
    static MADE: OnceLock<Vec<Spot>> = OnceLock::new();
    MADE.get_or_init(strew)
}

/// Laid down latest first, so what froze early lies on top of what froze late.
fn strew() -> Vec<Spot> {
    let mut spots = vec![[0.0, 1.0]; WIDE * HIGH];
    let mut seed = 0;
    let mut rand = || {
        seed += 1;
        hash(seed, 77, 3)
    };
    for i in 0..NEEDLES {
        let late = 1.0 - i as f64 / NEEDLES as f64;
        let (x, y) = (rand() * TILE, rand() * TILE);
        // Neighbours lie on one lattice, turned a little from the next patch's.
        let patch = noise(x / 64.0, y / 64.0, 11) * PI;
        let angle = patch + ((rand() * 3.0).floor() * PI) / 3.0 + (rand() - 0.5) * 0.16;
        let long = if rand() < 0.05 {
            4.0 + 7.0 * rand()
        } else {
            0.7 + 2.6 * rand().powi(3)
        };
        let g = ((late * 250.0).round() / 255.0) as f32;
        let bright = (0.08 + 0.8 * rand().powi(6)) as f32;
        let thick = 0.35 + rand() * 0.4;
        let over = |v: f64| {
            if v < 9.0 {
                TILE
            } else if v > TILE - 9.0 {
                -TILE
            } else {
                0.0
            }
        };
        // Away from the tile's edges both are 0, so React lays each needle down four
        // times over. The ice owes its brightness to it.
        for ox in [0.0, over(x)] {
            for oy in [0.0, over(y)] {
                let at = [x + ox, y + oy];
                stroke(&mut spots, at, angle, long, thick, |s, a| {
                    s[0] += (1.0 - s[0]) * a * bright
                });
                stroke(&mut spots, at, angle, long, thick + 0.5, |s, a| s[1] += (g - s[1]) * a);
            }
        }
    }
    spots
}

/// One needle about `mid`, over each px by as much of it as it covers.
fn stroke(spots: &mut [Spot], mid: [f64; 2], angle: f64, long: f64, thick: f64, mut put: impl FnMut(&mut Spot, f32)) {
    let fine = FINE as f64;
    let (cx, cy) = (mid[0] * fine, mid[1] * fine);
    let (half, wide) = (long * fine / 2.0, thick * fine / 2.0);
    let (dy, dx) = angle.sin_cos();
    let (rx, ry) = (
        half * dx.abs() + wide * dy.abs() + 1.0,
        half * dy.abs() + wide * dx.abs() + 1.0,
    );
    if cx + rx < 0.0 || cy + ry < 0.0 || cx - rx > WIDE as f64 || cy - ry > HIGH as f64 {
        return;
    }
    let within = |far: f64, reach: f64| ((far + 0.5).min(reach) - (far - 0.5).max(-reach)).max(0.0);
    let span = |c: f64, r: f64, most: usize| (c - r).max(0.0) as usize..((c + r).ceil().max(0.0) as usize).min(most);
    for y in span(cy, ry, HIGH) {
        for x in span(cx, rx, WIDE) {
            let (px, py) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            let covers = within(px * dx + py * dy, half) * within(py * dx - px * dy, wide);
            if covers > 0.0 {
                put(&mut spots[y * WIDE + x], covers as f32);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// The means were read off React's own tile, in Chromium.
    #[test]
    fn it_is_as_bright_and_froze_as_late_as_reacts() {
        let mean = |c: usize| tile().iter().map(|s| s[c]).sum::<f32>() / tile().len() as f32 * 255.0;
        assert!((mean(0) - 44.5).abs() < 5.0, "{}", mean(0));
        assert!((mean(1) - 157.0).abs() < 3.0, "{}", mean(1));
    }
}
