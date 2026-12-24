//! `lib/confetti.ts`: a burst of paper from whatever was just settled.
//!
//! It outlives what fired it, so it is one layer over the window rather than
//! part of any row, and moves without a redraw of the view.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{Color, El, Live, LiveShape, Shape, el};

const COLORS: [u32; 5] = [0x10b981, 0x38bdf8, 0xf59e0b, 0xf472b6, 0xa78bfa];
const COUNT: usize = 44;
const GRAVITY: f32 = 0.28;
const DRAG: f32 = 0.985;
const FADE: f32 = 0.012;
/// Paper this far under the window's foot is gone.
const FLOOR: f32 = 40.0;
const FRAME: Duration = Duration::from_micros(16_667);

struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    spin: f32,
    vspin: f32,
    size: f32,
    color: Color,
    life: f32,
}

/// Paper in the air. The app has one of its own; this is for drawing a burst
/// stopped at a frame.
#[derive(Default)]
pub struct Paper {
    particles: Vec<Particle>,
}

/// xorshift64*: which way paper flies needs no more than that.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u32 << 24) as f32
    }
}

impl Paper {
    /// Throws one burst from `(x, y)`.
    pub fn burst(&mut self, [x, y]: [f32; 2], seed: u64) {
        let mut dice = Dice(seed | 1);
        self.particles.extend((0..COUNT).map(|_| {
            // An upward cone: half a full circle's paper starts by going down
            // through the rows below, which reads as a spill.
            let angle = -FRAC_PI_2 + (dice.roll() - 0.5) * PI * 0.9;
            let speed = 4.0 + dice.roll() * 5.0;
            Particle {
                x,
                y,
                vx: angle.cos() * speed,
                vy: angle.sin() * speed,
                spin: dice.roll() * PI,
                vspin: (dice.roll() - 0.5) * 0.35,
                size: 4.0 + dice.roll() * 4.0,
                color: Color::srgb(COLORS[(dice.roll() * COLORS.len() as f32) as usize]),
                life: 1.0,
            }
        }));
    }

    /// One frame on, in a window `height` tall. Answers whether any is left.
    pub fn step(&mut self, height: f32) -> bool {
        self.particles.retain(|p| p.life > 0.0 && p.y < height + FLOOR);
        for p in &mut self.particles {
            p.vx *= DRAG;
            p.vy = p.vy * DRAG + GRAVITY;
            p.x += p.vx;
            p.y += p.vy;
            p.spin += p.vspin;
            p.life -= FADE;
        }
        !self.particles.is_empty()
    }

    /// The paper as it is now.
    pub fn draw(&self, shape: Shape) -> Shape {
        self.particles.iter().fold(shape, |shape, p| {
            // Squashing the height by the spin is the whole flutter: a rectangle
            // turning edge-on reads as paper instead of as a dot.
            let squash = p.spin.cos().abs() * 0.8 + 0.2;
            let (sin, cos) = p.spin.sin_cos();
            let (l, r) = (-p.size / 2.0, p.size / 2.0);
            let (t, b) = (l * squash, (l + p.size * 0.6) * squash);
            let corner = |x: f32, y: f32| [p.x + x * cos - y * sin, p.y + x * sin + y * cos];
            shape.fill(
                [corner(l, t), corner(r, t), corner(r, b), corner(l, b)],
                p.color.alpha(p.life.clamp(0.0, 1.0)),
            )
        })
    }
}

#[derive(Default)]
struct Air {
    paper: Paper,
    flying: bool,
}

static AIR: LazyLock<Mutex<Air>> = LazyLock::new(Mutex::default);
static SHAPE: LazyLock<LiveShape> = LazyLock::new(LiveShape::default);
static WINDOW: LazyLock<Live<[f32; 4]>> = LazyLock::new(|| Live::new([0.0; 4]));
static STILL: AtomicBool = AtomicBool::new(false);

/// The sheet every burst is drawn on, over everything else in the window.
pub fn confetti_layer(reduced_motion: bool) -> El {
    STILL.store(reduced_motion, Ordering::Relaxed);
    el().key("confetti")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        // `pointer-events-none`, or it takes the wheel from the whole window.
        .inert()
        .drawn_rect_into(&WINDOW)
        .live_shape(&SHAPE)
        .raise()
        .a11y_hidden()
}

/// Throws a burst from the middle of `from`, a rect in window points. Nothing
/// under reduced motion: it is decoration with nothing to read in it.
pub fn burst_confetti(from: [f32; 4]) {
    if STILL.load(Ordering::Relaxed) {
        return;
    }
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    let [x, y, w, h] = from;
    let mut air = AIR.lock().unwrap_or_else(PoisonError::into_inner);
    air.paper.burst([x + w / 2.0, y + h / 2.0], seed);
    // Drawn with the click itself: a frame behind it reads as lag.
    SHAPE.update(|shape| air.paper.draw(shape));
    if !std::mem::replace(&mut air.flying, true) {
        std::thread::spawn(fly);
    }
}

fn fly() {
    loop {
        std::thread::sleep(FRAME);
        let mut air = AIR.lock().unwrap_or_else(PoisonError::into_inner);
        air.flying = air.paper.step(WINDOW.get()[3]);
        SHAPE.update(|shape| air.paper.draw(shape));
        if !air.flying {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_starts_at_one_point_and_goes_up() {
        let mut paper = Paper::default();
        paper.burst([100.0, 200.0], 7);
        assert_eq!(paper.particles.len(), 44);
        for p in &paper.particles {
            assert_eq!((p.x, p.y), (100.0, 200.0));
            assert!(p.vy < 0.0, "a cone, never a spill");
            assert!((4.0..=9.0).contains(&p.vx.hypot(p.vy)));
            assert!((4.0..=8.0).contains(&p.size));
        }
    }

    #[test]
    fn paper_falls_and_fades_until_none_is_left() {
        let mut paper = Paper::default();
        paper.burst([100.0, 200.0], 7);
        let before = paper.particles[0].vy;
        assert!(paper.step(10_000.0));
        let p = &paper.particles[0];
        assert_eq!(p.vy, before * 0.985 + 0.28);
        assert_eq!(p.life, 1.0 - 0.012);
        let frames = (1..).take_while(|_| paper.step(10_000.0)).count();
        assert_eq!(frames, 83, "1 / .012, less the first");
        assert!(paper.draw(Shape::new()).is_empty());
    }

    #[test]
    fn paper_under_the_window_is_dropped() {
        let mut paper = Paper::default();
        paper.burst([100.0, 200.0], 7);
        assert!(!paper.step(160.0));
    }
}
