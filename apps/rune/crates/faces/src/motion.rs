//! How a face moves, as `BotFace.css` and `BotFace.tsx` time it. Pure: a time in,
//! a pose out. Distances are in the face's 100-unit box, times in seconds.

use rune::Easing;

/// CSS's `ease-in-out`, eased per keyframe interval as a browser does.
const EASE: Easing = Easing::EASE_IN_OUT;

/// The value at `at` (0 to 1) along keyframes, each a time, a value and the curve to the next.
fn keyframes<const N: usize>(at: f64, frames: [(f64, f32, Easing); N]) -> f32 {
    let next = frames.iter().position(|f| f.0 > at).unwrap_or(N - 1).max(1);
    let (a, b) = (&frames[next - 1], &frames[next]);
    let t = ((at - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) as f32;
    a.1 + (b.1 - a.1) * a.2.eval(t)
}

/// How far a face moves, and how fast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// One breath and glance.
    pub cycle: f64,
    pub blink: f64,
    pub rare: bool,
    /// The body's scale at the top of a breath.
    pub breathe: f32,
    pub left: f32,
    pub right: f32,
}

impl Pace {
    /// `pace` runs alive from half speed (10s breath, 4s blink) to double, its reach
    /// from 0.6 to 1.4. None, as when working, is the middle speed at half the reach.
    /// Row sizes move at 0.4 of it.
    pub fn new(subtle: bool, pace: Option<f32>, rare: bool) -> Pace {
        let speed = pace.map_or(1.0, |p| 2f64.powf(2.0 * (p as f64 - 0.5)));
        let reach = pace.map_or(0.5, |p| 0.6 + 0.8 * p) * if subtle { 0.4 } else { 1.0 };
        // To the places BotFace writes them in, for a cycle runs long enough to tell.
        let to = |places: f64, v: f64| (v * places).round() / places;
        Pace {
            cycle: to(100.0, 5.0 / speed),
            blink: to(100.0, if rare { 4.0 } else { 2.0 } / speed),
            rare,
            breathe: to(1e4, 1.0 + 0.075 * reach as f64) as f32,
            left: to(100.0, -6.0 * reach as f64) as f32,
            right: to(100.0, 4.0 * reach as f64) as f32,
        }
    }

    /// The body's scale `t` seconds into its breath.
    pub fn breath(&self, t: f64) -> f32 {
        let at = (t / self.cycle).rem_euclid(1.0);
        let up = self.breathe;
        keyframes(
            at,
            [
                (0.0, 1.0, EASE),
                (0.15, 1.0, EASE),
                (0.42, up, EASE),
                (0.50, up, EASE),
                (0.77, 1.0, EASE),
                (1.0, 1.0, EASE),
            ],
        )
    }

    /// How far the eyes look aside: left, then right, at the breath's peak.
    pub fn glance(&self, t: f64) -> f32 {
        let at = (t / self.cycle).rem_euclid(1.0);
        let (l, r) = (self.left, self.right);
        keyframes(
            at,
            [
                (0.0, 0.0, EASE),
                (0.30, 0.0, EASE),
                (0.38, l, EASE),
                (0.55, l, EASE),
                (0.62, r, EASE),
                (0.72, r, EASE),
                (0.82, 0.0, EASE),
                (1.0, 0.0, EASE),
            ],
        )
    }

    /// The eyes' height: a pill, a dot, a dash, and back.
    pub fn lids(&self, t: f64) -> f32 {
        let at = (t / self.blink).rem_euclid(1.0);
        let shut = Easing::cubic(0.55, 0.0, 0.9, 0.45);
        let open = Easing::cubic(0.1, 0.55, 0.45, 1.0);
        // Rare: a cycle twice as long, the blink in half its share of it.
        let [down, hold, up] = if self.rare {
            [0.4275, 0.435, 0.4725]
        } else {
            [0.455, 0.47, 0.545]
        };
        keyframes(
            at,
            [
                (0.0, 1.0, EASE),
                (0.4, 1.0, shut),
                (down, 0.12, EASE),
                (hold, 0.12, open),
                (up, 1.0, EASE),
                (1.0, 1.0, EASE),
            ],
        )
    }
}

/// How high the `i`th typing dot is and its opacity, `t` seconds into the work.
pub fn typing_dot(i: usize, t: f64) -> (f32, f32) {
    let t = t - 0.15 * i as f64;
    // Before its turn a dot rests as drawn, not as its first keyframe.
    if t < 0.0 {
        return (0.0, 1.0);
    }
    let at = (t / 1.2).rem_euclid(1.0);
    let up = keyframes(
        at,
        [(0.0, 0.0, EASE), (0.3, 1.0, EASE), (0.6, 0.0, EASE), (1.0, 0.0, EASE)],
    );
    (-4.0 * up, 0.7 + 0.3 * up)
}

/// The eyes turning into typing dots and back: 0.3s, and from where it is when turned round.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fade {
    from: f32,
    to: f32,
    since: f64,
}

impl Fade {
    /// At rest, on or off.
    pub fn settled(on: bool) -> Fade {
        let to = f32::from(u8::from(on));
        Fade {
            from: to,
            to,
            since: 0.0,
        }
    }

    /// Starts toward on or off from wherever it is.
    pub fn turn(&mut self, on: bool, now: f64) {
        let to = f32::from(u8::from(on));
        if to != self.to {
            *self = Fade {
                from: self.at(now),
                to,
                since: now,
            };
        }
    }

    fn length(&self) -> f64 {
        0.3 * (self.to - self.from).abs() as f64
    }

    /// Whether it is still on its way.
    pub fn moving(&self, now: f64) -> bool {
        now - self.since < self.length()
    }

    /// How far on it is, `0.0` to `1.0`.
    pub fn at(&self, now: f64) -> f32 {
        if !self.moving(now) {
            return self.to;
        }
        let t = ((now - self.since) / self.length()).clamp(0.0, 1.0) as f32;
        self.from + (self.to - self.from) * EASE.eval(t)
    }
}

/// `[a, b, c, d, x, y]`, as SVG's `matrix()`.
pub type Affine = [f32; 6];

/// Where the eyes look, in degrees, and how much the face has grown, in percent.
/// `yaw` turns right, `pitch` tips up, `roll` tilts anticlockwise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub grow: f32,
}

impl Pose {
    fn lanes(self) -> [f32; 4] {
        [self.yaw, self.pitch, self.roll, self.grow]
    }

    fn of([yaw, pitch, roll, grow]: [f32; 4]) -> Pose {
        Pose { yaw, pitch, roll, grow }
    }

    /// Looking at a pointer `x`, `y` from the face's middle, each -1 to 1 at its edges.
    pub fn toward(x: f32, y: f32) -> Pose {
        const REACH: f32 = 32.0;
        const TILT: f32 = 0.6;
        let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
        Pose {
            yaw: x * REACH,
            pitch: -y * REACH,
            roll: x * REACH * TILT,
            grow: 6.0,
        }
    }
}

/// The eyes on their critically damped spring toward the pointer. It keeps its speed
/// through a new target, so a moving pointer never makes it stutter.
#[derive(Clone, Copy, Debug, Default)]
pub struct Follow {
    pub pose: Pose,
    speed: [f32; 4],
    pub target: Pose,
}

impl Follow {
    /// Radians a second: halfway in 35ms, 90% in 81ms.
    const SPRING: f32 = 48.0;

    /// Moves `dt` seconds on, by the spring's exact step. True once it has settled.
    pub fn step(&mut self, dt: f64) -> bool {
        // A window coming back hands over one long frame.
        let dt = dt.clamp(0.0, 0.064) as f32;
        let decay = (-Self::SPRING * dt).exp();
        let (mut pose, target) = (self.pose.lanes(), self.target.lanes());
        let mut rest = 0.0;
        for i in 0..4 {
            let off = pose[i] - target[i];
            let pull = self.speed[i] + Self::SPRING * off;
            pose[i] = target[i] + (off + pull * dt) * decay;
            self.speed[i] = (self.speed[i] - Self::SPRING * pull * dt) * decay;
            rest += (pose[i] - target[i]).abs() + self.speed[i].abs() / Self::SPRING;
        }
        self.pose = Pose::of(pose);
        rest < 0.05
    }
}

/// The eyes sit on a sphere of this radius about the box's middle, so a turn slides
/// them toward an edge, tilts them and narrows the far one.
const SPHERE: f32 = 36.0;

fn turn([x, y, z]: [f32; 3], look: Pose) -> [f32; 2] {
    let (sa, ca) = look.yaw.to_radians().sin_cos();
    let (sb, cb) = look.pitch.to_radians().sin_cos();
    let (sc, cc) = (-look.roll).to_radians().sin_cos();
    let x1 = x * ca + z * sa;
    let z1 = -x * sa + z * ca;
    let y2 = y * cb - z1 * sb;
    [50.0 + x1 * cc - y2 * sc, 50.0 + x1 * sc + y2 * cc]
}

/// An eye at `centre` seen on the turned sphere: from its own frame to the box.
fn eye_frame(centre: [f32; 2], look: Pose) -> Affine {
    let on_sphere = |x: f32, y: f32| {
        let (dx, dy) = (x - 50.0, y - 50.0);
        let z = (SPHERE * SPHERE - dx * dx - dy * dy).max(1.0).sqrt();
        let k = SPHERE / (dx * dx + dy * dy + z * z).sqrt();
        [dx * k, dy * k, z * k]
    };
    let d = 0.5;
    let [cx, cy] = turn(on_sphere(centre[0], centre[1]), look);
    let [rx, ry] = turn(on_sphere(centre[0] + d, centre[1]), look);
    let [ux, uy] = turn(on_sphere(centre[0], centre[1] + d), look);
    [(rx - cx) / d, (ry - cy) / d, (ux - cx) / d, (uy - cy) / d, cx, cy]
}

/// `a` after `b`.
pub fn compose(a: Affine, b: Affine) -> Affine {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn invert([a, b, c, d, e, f]: Affine) -> Affine {
    let det = a * d - b * c;
    [
        d / det,
        -b / det,
        -c / det,
        a / det,
        (c * f - d * e) / det,
        (b * e - a * f) / det,
    ]
}

/// Moves an eye drawn flat at `centre` to where `look` puts it. Looking ahead leaves
/// the flat drawing exactly as it is.
pub fn eye_transform(centre: [f32; 2], look: Pose) -> Affine {
    compose(eye_frame(centre, look), invert(eye_frame(centre, Pose::default())))
}

/// How far through its cycle a face starts, so faces side by side are out of step.
pub fn phase(seed: &str) -> f64 {
    (crate::avatar::hash(seed) % 5000) as f64 / 1000.0
}

#[cfg(test)]
#[path = "motion_tests.rs"]
mod tests;
