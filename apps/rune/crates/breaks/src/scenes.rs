//! The stick figures (`breakScenes.tsx`): each a function of time, in a
//! 160×110 box with the ground at y≈102.

use std::f64::consts::{PI, TAU};

use rune::{Color, LineCap, Path, Shape};

/// A drawing at a time in seconds, or on its best pose for `None`.
pub type Scene = fn(Option<f64>) -> Drawing;

/// The box every scene is drawn in.
pub const BOX: (f64, f64) = (160.0, 110.0);

type Pt = [f64; 2];

/// One stroke, or a filled dot where `width` is 0.
struct Mark {
    path: Path,
    width: f64,
    opacity: f32,
}

/// What a scene draws, in the box's own units, transforms already applied.
pub struct Drawing {
    marks: Vec<Mark>,
    width: f64,
    /// `translate(x y) scale(sx s)`: a point's x, then y.
    at: [(f64, f64); 2],
}

impl Drawing {
    fn new() -> Drawing {
        Drawing {
            marks: Vec::new(),
            width: 3.5,
            at: [(0.0, 1.0); 2],
        }
    }

    /// Draws what follows inside `translate(x y) scale(sx s)`, `width` thick.
    fn group(&mut self, x: (f64, f64), y: (f64, f64), width: f64) {
        (self.at, self.width) = ([x, y], width);
    }

    /// Back to the box's own units.
    fn end_group(&mut self) {
        let fresh = Drawing::new();
        (self.at, self.width) = (fresh.at, fresh.width);
    }

    fn put(&self, p: Pt) -> [f32; 2] {
        [0, 1].map(|i| (self.at[i].0 + self.at[i].1 * p[i]) as f32)
    }

    fn stroke(&mut self, path: Path, width: f64, opacity: f64) {
        self.marks.push(Mark {
            path,
            width: width * self.at[1].1,
            opacity: opacity as f32,
        });
    }

    fn line(&self, points: &[Pt]) -> Path {
        let mut points = points.iter().map(|p| self.put(*p));
        let first = Path::new().move_to(points.next().unwrap_or_default());
        points.fold(first, |path, p| path.line_to(p))
    }

    fn lines(&mut self, lines: &[Vec<Pt>], width: f64) {
        let mut path = Path::new();
        for line in lines {
            path.subpaths.extend(self.line(line).subpaths);
        }
        self.stroke(path, width, 1.0);
    }

    fn head(&mut self, [hx, hy]: Pt, look: f64) {
        let ex = hx + look * 3.0;
        let k = self.at[1].1 as f32;
        let circle = |at, r: f32| Path::arc(at, r * k, 0.0, std::f32::consts::TAU).close();
        self.stroke(circle(self.put([hx, hy]), 10.0), self.width, 1.0);
        for side in [-4.0, 4.0] {
            let eye = circle(self.put([ex + side, hy - 2.0]), 1.4);
            self.stroke(eye, 0.0, 1.0);
        }
        let smile = Path::new()
            .move_to(self.put([ex - 5.0, hy + 3.0]))
            .quad_to(self.put([ex, hy + 8.0]), self.put([ex + 5.0, hy + 3.0]));
        self.stroke(smile, 2.5, 1.0);
    }

    /// The stick figure, drawn from a pose so every scene shares one body and
    /// limbs keep their length however they move.
    fn figure(&mut self, pose: &Pose) {
        let Pose { hip, spine, .. } = *pose;
        let shoulder = at(hip, spine, SHOULDER);
        let left = at(shoulder, spine - 90.0, pose.shoulders);
        let right = at(shoulder, spine + 90.0, pose.shoulders);
        self.head(at(at(hip, spine, NECK), spine + pose.nod, HEAD - NECK), pose.look);
        let mut lines = vec![vec![hip, at(hip, spine, NECK)]];
        if pose.shoulders != 0.0 {
            lines.push(vec![left, right]);
        }
        lines.extend([
            limb(left, pose.arms[0], ARM),
            limb(right, pose.arms[1], ARM),
            limb(hip, pose.legs[0], LEG),
            limb(hip, pose.legs[1], LEG),
        ]);
        self.lines(&lines, self.width);
    }

    /// A plus that twinkles, slowly and out of step with its neighbours.
    fn sparkle(&mut self, [x, y]: Pt, r: f64, t: f64, phase: f64) {
        let q = r * (0.7 + 0.3 * (TAU * (t / 1.8 + phase)).sin());
        self.lines(&[vec![[x, y - q], [x, y + q]], vec![[x - q, y], [x + q, y]]], 2.5);
    }

    /// Everything drawn in `ink`, scaled to stand in `size` points.
    pub fn shape(&self, size: [f32; 2], ink: Color) -> Shape {
        let k = (size[0] / BOX.0 as f32).min(size[1] / BOX.1 as f32);
        let mut shape = Shape::new();
        for mark in &self.marks {
            let mut path = mark.path.clone();
            for p in path.subpaths.iter_mut().flat_map(|s| &mut s.points) {
                *p = p.map(|n| n * k);
            }
            let ink = ink.alpha(ink.a * mark.opacity);
            shape = match mark.width as f32 * k {
                0.0 => shape.fill_path(&path, ink),
                width => shape.stroke_path(&path, width, LineCap::Round, ink),
            };
        }
        shape
    }

    /// The left, top, right and bottom its paths reach, strokes not counted.
    #[cfg(test)]
    fn bounds(&self) -> [f32; 4] {
        let points = self
            .marks
            .iter()
            .flat_map(|m| m.path.subpaths.iter().flat_map(|s| &s.points));
        points.fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        })
    }
}

/// A two-bone limb: forward angles (upper, then the bend relative to it), or a
/// target the end reaches for with the middle joint bent to `flip`'s side.
#[derive(Clone, Copy)]
enum Limb {
    Fk(f64, f64),
    Ik(Pt, f64),
}
use Limb::{Fk, Ik};

/// `shoulders` is half the shoulder width; at 0 both arms leave one point,
/// which reads fine side on and crowds the head face on. `nod` turns the head
/// off the spine's line.
struct Pose {
    hip: Pt,
    spine: f64,
    look: f64,
    nod: f64,
    shoulders: f64,
    arms: [Limb; 2],
    legs: [Limb; 2],
}

const NECK: f64 = 36.0;
const SHOULDER: f64 = 32.0;
const HEAD: f64 = 46.0;
const ARM: [f64; 2] = [17.0, 16.0];
const LEG: [f64; 2] = [17.0, 17.0];

/// Angles are degrees clockwise from straight up: 90 is right, 180 is down.
fn at(p: Pt, a: f64, len: f64) -> Pt {
    [p[0] + a.to_radians().sin() * len, p[1] - a.to_radians().cos() * len]
}

fn lerp(a: f64, b: f64, w: f64) -> f64 {
    a + (b - a) * w
}

fn ease(x: f64) -> f64 {
    let c = x.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

/// 0..1 and back, resting a beat at each end.
fn swing(t: f64, period: f64) -> f64 {
    ease((1.0 - (TAU * t / period).cos()) / 2.0)
}

/// 0..1 and back over a cycle: down from `from` to `low`, held to `hold`, up
/// over the next `up`.
fn rep(c: f64, from: f64, low: f64, hold: f64, up: f64) -> f64 {
    if c < from {
        0.0
    } else if c < low {
        ease((c - from) / (low - from))
    } else if c < hold {
        1.0
    } else {
        1.0 - ease((c - hold) / up)
    }
}

/// Where a limb's middle joint and end land. Reaching past full length
/// straightens it toward the target rather than stretching it.
fn joint(root: Pt, limb: Limb, [l1, l2]: [f64; 2]) -> [Pt; 2] {
    let (target, flip) = match limb {
        Fk(upper, bend) => {
            let mid = at(root, upper, l1);
            return [mid, at(mid, upper + bend, l2)];
        }
        Ik(target, flip) => (target, flip),
    };
    let (dx, dy) = (target[0] - root[0], target[1] - root[1]);
    let d = dx.hypot(dy).min(l1 + l2 - 0.01);
    let base = dy.atan2(dx);
    let bend = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).min(1.0).acos();
    let a = base + flip * bend;
    [
        [root[0] + a.cos() * l1, root[1] + a.sin() * l1],
        [root[0] + base.cos() * d, root[1] + base.sin() * d],
    ]
}

fn limb(root: Pt, limb: Limb, len: [f64; 2]) -> Vec<Pt> {
    let [mid, end] = joint(root, limb, len);
    vec![root, mid, end]
}

/// The right arm held out at shoulder height, elbow soft and a little
/// forward, in body space: x right, y down, z toward the viewer. The left arm
/// is its mirror.
const REACH: [[f64; 3]; 3] = [[8.0, 0.0, 0.0], [24.0, 3.0, 5.0], [39.0, 6.0, 11.0]];

/// A standing twist: hips planted, the shoulders and outstretched arms turn
/// about the spine. Seen from a little above, so what swings toward the viewer
/// sits lower, and the arm swinging behind fades back.
pub fn twist(t: Option<f64>) -> Drawing {
    let turn = 58_f64.to_radians() * (2.0 * swing(t.unwrap_or(0.0), 3.4) - 1.0);
    let (sn, cs) = turn.sin_cos();
    let view = |side: f64| {
        REACH.map(|[x, y, z]| {
            let x = side * x;
            let depth = z * cs - x * sn;
            ([80.0 + x * cs + z * sn, 38.0 + y + 0.2 * depth], depth)
        })
    };
    let (right, left) = (view(1.0), view(-1.0));
    let hip = [80.0, 68.0];
    let (back, front) = if right[1].1 < left[1].1 {
        (right, left)
    } else {
        (left, right)
    };
    let mut d = Drawing::new();
    d.head([80.0 + 1.5 * sn, 22.0], 0.8 * sn);
    let body = [
        vec![hip, [80.0, 32.0]],
        limb(hip, Ik([70.0, 101.0], 1.0), LEG),
        limb(hip, Ik([90.0, 101.0], -1.0), LEG),
    ];
    d.lines(&body, d.width);
    d.stroke(d.line(&back.map(|p| p.0)), d.width, 1.0 - 0.5 * ease(-back[2].1 / 25.0));
    d.lines(&[vec![left[0].0, right[0].0]], d.width);
    d.lines(&[front.map(|p| p.0).to_vec()], d.width);
    d
}

/// Pull-ups, face on: a wide grip, the elbows flaring out as the chin rises
/// over the bar, and back down to a dead hang, legs straight.
pub fn pull_up(t: Option<f64>) -> Drawing {
    let t = t.unwrap_or(1.1);
    let up = rep((t % 2.8) / 2.8, 0.1, 0.42, 0.56, 0.38);
    let bar = 22.0;
    let sway = 1.2 * (TAU * t / 2.8 - 1.0).sin();
    let mut d = Drawing::new();
    // Drawn larger than the box and scaled in, so the chin over the bar and the hang both fit.
    d.group((12.0, 0.85), (4.85, 0.85), 4.1);
    let frame = [
        vec![[34.0, bar], [126.0, bar]],
        vec![[40.0, 0.0], [40.0, bar]],
        vec![[120.0, 0.0], [120.0, bar]],
    ];
    d.lines(&frame, 4.6);
    d.figure(&Pose {
        hip: [80.0, lerp(bar + 28.5, bar + 1.0, up) + SHOULDER],
        spine: 0.0,
        look: 0.0,
        nod: 0.0,
        shoulders: 8.0,
        arms: [Ik([54.0, bar], -1.0), Ik([106.0, bar], 1.0)],
        legs: [Fk(174.0 + sway, 0.0), Fk(186.0 + sway, 0.0)],
    });
    d
}

const SAMPLES: usize = 16;
/// A sampled arm, relative to its shoulder, so two shapes can be blended point
/// by point however differently they bend.
type Arm = [Pt; SAMPLES + 1];

fn curved(c1: Pt, c2: Pt, e: Pt) -> Arm {
    std::array::from_fn(|i| {
        let u = i as f64 / SAMPLES as f64;
        let v = 1.0 - u;
        [0, 1].map(|k| 3.0 * v * v * u * c1[k] + 3.0 * v * u * u * c2[k] + u.powi(3) * e[k])
    })
}

fn bent(elbow: Pt, hand: Pt) -> Arm {
    std::array::from_fn(|i| {
        let u = 2.0 * i as f64 / SAMPLES as f64;
        [0, 1].map(|k| {
            if u <= 1.0 {
                elbow[k] * u
            } else {
                lerp(elbow[k], hand[k], u - 1.0)
            }
        })
    })
}

/// Blends two right-side arms in polar terms about the shoulder, so the arm
/// sweeps round its side instead of shrinking through the body.
fn sweep(p: Arm, q: Arm, w: f64) -> Arm {
    let polar = |[x, y]: Pt| {
        let ang = x.atan2(-y);
        (x.hypot(y), if ang < -PI / 2.0 { ang + TAU } else { ang })
    };
    std::array::from_fn(|i| {
        let ((r1, a1), (r2, a2)) = (polar(p[i]), polar(q[i]));
        let (r, an) = (lerp(r1, r2, w), lerp(a1, a2, w));
        [an.sin() * r, -an.cos() * r]
    })
}

fn mirror(arm: Arm) -> Arm {
    arm.map(|[x, y]| [-x, y])
}

/// A side bend, one side and then the other: the spine curves, the top arm
/// arcs over the head, the other hand rests on the hip. Between sides the arms
/// trade places.
pub fn side_bend(t: Option<f64>) -> Drawing {
    let arm_up = curved([18.0, -4.0], [23.0, -22.0], [19.0, -36.0]);
    let arm_over = curved([21.0, -21.0], [9.0, -42.0], [-26.0, -37.0]);
    let on_hip = bent([15.0, 13.0], [3.0, 25.0]);
    let on_hip_leant = bent([14.0, 14.0], [-2.0, 20.0]);

    let t = t.unwrap_or(1.2);
    let u = t % 3.0;
    let w = if u < 0.95 {
        ease(u / 0.95)
    } else if u < 1.45 {
        1.0
    } else {
        ease((2.4 - u) / 0.95)
    };
    let k = if u < 2.4 { 0.0 } else { ease((u - 2.4) / 0.6) };
    let bend = -46.0 * w;
    let hip = [80.0, 68.0];
    let c = at(hip, 0.12 * bend, 20.0);
    let neck = at(c, bend, 16.0);
    // Lower down the spine than the neck, so the arm arcing over clears the head.
    let q: f64 = 0.72;
    let shoulder: Pt = [0, 1].map(|i| (1.0 - q).powi(2) * hip[i] + 2.0 * q * (1.0 - q) * c[i] + q * q * neck[i]);
    let over = sweep(sweep(arm_up, arm_over, w), on_hip, k);
    let low = mirror(sweep(sweep(on_hip, on_hip_leant, w), arm_up, k));
    let from_shoulder = |arm: Arm| arm.map(|[x, y]| [shoulder[0] + x, shoulder[1] + y]).to_vec();

    let mut d = Drawing::new();
    // Every other bend is the first one mirrored; at the hand-over both drawings are the same.
    // Scaled to 0.9 about the feet, stroke kept, or the arm over the head leaves the box.
    let x = if (t / 3.0).floor() % 2.0 != 0.0 {
        (152.0, -0.9)
    } else {
        (8.0, 0.9)
    };
    d.group(x, (10.1, 0.9), 3.9);
    d.head(at(neck, bend, 10.0), -0.6 * w);
    let spine = Path::new().move_to(d.put(hip)).quad_to(d.put(c), d.put(neck));
    d.stroke(spine, d.width, 1.0);
    let limbs = [
        from_shoulder(over),
        from_shoulder(low),
        limb(hip, Ik([68.0, 101.0], 1.0), LEG),
        limb(hip, Ik([92.0, 101.0], -1.0), LEG),
    ];
    d.lines(&limbs, d.width);
    d.end_group();
    d.sparkle([30.0, 46.0], 5.0, t, 0.0);
    d.sparkle([130.0, 46.0], 4.0, t, 0.5);
    d
}

/// A walk cycle in place, the footprints sliding away behind.
pub fn strut(t: Option<f64>) -> Drawing {
    let t = t.unwrap_or(0.2);
    let p = TAU * t / 1.1;
    let (sn, cs) = p.sin_cos();
    let slide = (t * 40.0) % 22.0;
    let prints: Vec<_> = (0..)
        .map(|i| 8.0 - slide + 22.0 * f64::from(i))
        .take_while(|x| *x < 72.0)
        .filter(|x| *x > 2.0)
        .map(|x| vec![[x, 101.0], [x + 8.0, 101.0]])
        .collect();
    let mut d = Drawing::new();
    d.lines(&prints, 3.0);
    d.figure(&Pose {
        hip: [98.0, 67.0 - 1.5 * (2.0 * p).cos()],
        spine: 5.0,
        look: 0.6,
        nod: 0.0,
        shoulders: 0.0,
        arms: [Fk(180.0 + 30.0 * sn, -30.0), Fk(180.0 - 30.0 * sn, -30.0)],
        legs: [
            Fk(180.0 - 26.0 * sn, 50.0 * cs.max(0.0)),
            Fk(180.0 + 26.0 * sn, 50.0 * (-cs).max(0.0)),
        ],
    });
    d
}

/// Push-ups, side on: one rigid line from the toes, hands planted under the
/// shoulders, the elbows folding back toward the feet on the way down. Down
/// slow, a beat at the bottom, up quicker, a breath at the top.
pub fn push_up(t: Option<f64>) -> Drawing {
    let t = t.unwrap_or(0.0);
    let down = rep((t % 2.4) / 2.4, 0.14, 0.58, 0.66, 0.3);
    let feet = [134.0, 102.0];
    let hand = [82.0, 102.0];
    let spine = lerp(29.5, 6.0, down) - 90.0;
    let mut d = Drawing::new();
    d.lines(&[vec![[10.0, 104.0], [150.0, 104.0]]], 2.5);
    d.figure(&Pose {
        hip: at(feet, spine, 34.0),
        spine,
        look: -0.7,
        nod: lerp(12.0, 34.0, down),
        shoulders: 0.0,
        arms: [Ik(hand, -1.0); 2],
        legs: [Ik(feet, 1.0); 2],
    });
    d.sparkle([112.0, 44.0], 5.0, t, 0.0);
    d.sparkle([138.0, 64.0], 4.0, t, 0.5);
    d
}

/// Squats, side on: hips back and down until the thighs are level, knees over
/// the toes, chest leaning in and arms raised straight out front to balance.
/// Down slow, a beat at the bottom, up quicker, a breath at the top.
pub fn squat(t: Option<f64>) -> Drawing {
    let t = t.unwrap_or(1.35);
    let down = rep((t % 2.4) / 2.4, 0.12, 0.5, 0.62, 0.3);
    let spine = lerp(2.0, 38.0, down);
    let mut d = Drawing::new();
    d.lines(&[vec![[40.0, 104.0], [132.0, 104.0]]], 2.5);
    d.figure(&Pose {
        hip: [lerp(85.0, 72.0, down), lerp(68.0, 84.0, down)],
        spine,
        look: 0.7,
        nod: 4.0 - spine,
        shoulders: 0.0,
        // Side on, so each pair is drawn as one: two lines a hair apart read as a smudge.
        arms: [Fk(lerp(162.0, 92.0, down), lerp(-24.0, 0.0, down)); 2],
        legs: [Ik([86.0, 102.0], -1.0); 2],
    });
    d.sparkle([42.0, 44.0], 5.0, t, 0.0);
    d.sparkle([130.0, 30.0], 4.0, t, 0.5);
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CARDS;

    /// The demo page's Check framing: six seconds of each, a stroke
    /// overhanging its path by about 2.
    #[test]
    fn no_drawing_leaves_its_box() {
        for card in &CARDS {
            for t in (0..360).map(|f| Some(f64::from(f) / 60.0)).chain([None]) {
                let [x0, y0, x1, y1] = (card.scene)(t).bounds().map(f32::round);
                assert!(
                    x0 >= 2.0 && y0 >= 2.0 && x1 <= 158.0 && y1 <= 108.0,
                    "{} at {t:?}: {x0} {y0} {x1} {y1}",
                    card.name
                );
            }
        }
    }

    #[test]
    fn a_limb_keeps_its_length_and_straightens_past_its_reach() {
        let long = |a: Pt, b: Pt| (a[0] - b[0]).hypot(a[1] - b[1]);
        for limb in [Fk(30.0, 40.0), Ik([12.0, 9.0], 1.0), Ik([90.0, 0.0], -1.0)] {
            let [mid, end] = joint([0.0, 0.0], limb, ARM);
            assert!((long([0.0, 0.0], mid) - ARM[0]).abs() < 1e-6);
            assert!((long(mid, end) - ARM[1]).abs() < 1e-6);
        }
        let [_, end] = joint([0.0, 0.0], Ik([90.0, 0.0], 1.0), ARM);
        assert!((end[0] - 32.99).abs() < 1e-6 && end[1].abs() < 1e-6);
    }
}
