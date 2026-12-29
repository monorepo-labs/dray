//! How big the scene is drawn and where its halves meet (`fit.ts`).

use crate::atlas::Atlas;

/// A box in points: from the page's top left, or its bottom left where said.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The scene is 2600 × 320 points, seen square on. Its left half is pinned to
/// the page's left and its right half to the right, and the two lie at the same
/// height wherever they meet, so it fits any width.
pub const WIDE: f64 = 2600.0;
pub const HIGH: f64 = 320.0;
/// How far the right half fades in over the left where they meet.
pub const SEAM: f64 = 48.0;
/// Where trees stand in the picture, so the two halves can meet between them.
const TREES: [(f64, f64); 16] = [
    (0.0, 183.0),
    (207.0, 367.0),
    (388.0, 483.0),
    (525.0, 620.0),
    (660.0, 784.0),
    (843.0, 906.0),
    (928.0, 1183.0),
    (1210.0, 1297.0),
    (1343.0, 1392.0),
    (1438.0, 1691.0),
    (1727.0, 1821.0),
    (1830.0, 1991.0),
    (2023.0, 2136.0),
    (2152.0, 2310.0),
    (2340.0, 2471.0),
    (2495.0, 2600.0),
];
/// The lit pine on the left and the tree and snowmen on the right stay whole.
const ENDS: (f64, f64) = (400.0, 470.0);
/// How far in from its own side each half's ground is drawn for sure: the moving
/// scene's halves are cut 1360 long, and slide up to 29 with the cursor.
const REACH: f64 = 1331.0;

/// Points to a point of the scene, and where across the page its halves meet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub k: f64,
    pub x: f64,
}

/// Near the middle of a page `w` wide, with no tall tree of either half inside the fade.
pub fn fit(w: f64) -> Fit {
    if w >= 0.84 * WIDE {
        return Fit {
            k: w / WIDE,
            x: w / 2.0,
        };
    }
    let base = (w / 1080.0).min(0.84);
    let tall = |at: f64| {
        TREES
            .iter()
            .fold(0.0, |most: f64, (a, b)| most.max((at - a).min(b - at)))
    };
    let mut best = Fit { k: base, x: w / 2.0 };
    let mut least = f64::INFINITY;
    let mut k = base * 0.93;
    while k <= base * 1.07 {
        let reach = REACH * k - SEAM / 2.0;
        let last = (w - ENDS.1 * k).min(reach);
        let mut x = (ENDS.0 * k).max(w - reach);
        while x <= last {
            let mut cost = (x - w / 2.0).abs() * 0.006 + (k / base - 1.0).abs() * 20.0;
            for i in -2..=2 {
                let at = (x + f64::from(i) * SEAM / 4.0) / k;
                cost += tall(at) + tall(WIDE - w / k + at);
            }
            if cost < least {
                least = cost;
                best = Fit { k, x };
            }
            x += 3.0;
        }
        k += base * 0.01;
    }
    best
}

/// How far up a page `w` wide its snow hides all behind it, a little under where it
/// stands lowest against the sky, and where it stands on the whole.
pub fn horizon(w: f64) -> [f64; 2] {
    let crest = &Atlas::get().crest;
    let lowest = crest.iter().copied().fold(HIGH, f64::min);
    let mean = crest.iter().sum::<f64>() / crest.len() as f64;
    [0.875 * lowest, mean].map(|up| up * fit(w).k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The furthest the ground slides with the cursor, as `World` has it.
    const SLIDE: f64 = 29.0;

    #[test]
    fn both_halves_have_ground_where_they_meet_at_any_width_and_any_slide() {
        let atlas = Atlas::get();
        let left = atlas.cut("ground.left");
        let left = left.x + left.w / atlas.px;
        let right = atlas.cut("ground.right").x;
        for w in 300..=4000 {
            let w = f64::from(w);
            let Fit { k, x } = fit(w);
            assert!(x + SEAM / 2.0 <= (left - SLIDE) * k + 0.5, "left half, {w} wide");
            assert!(
                x - SEAM / 2.0 >= w - (WIDE - right - SLIDE) * k - 0.5,
                "right half, {w} wide"
            );
        }
    }
}
