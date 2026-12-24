//! The site's long stripes, 2px every 6px (`Stripes.tsx`). Crossing one plucks
//! it where the pointer crossed, and the wave runs up and down it until it
//! settles.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rune::{Color, El, LineCap, LiveShape, Path, PointerEvent, Shape, Tx, canvas, canvas_live};
use ui_base::App;

const PITCH: f32 = 6.0;
const GAP: f32 = 12.0;
const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Wave speed², spring back to straight, and damping per tick.
const C2: f32 = 0.3;
const K: f32 = 0.004;
const DAMP: f32 = 0.98;
/// Black at 12%.
const INK: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0x1f as f32 / 255.0,
};

/// One string: how far each of its nodes, 12px apart, is off straight, and how fast it moves.
struct Wave {
    off: Vec<f32>,
    speed: Vec<f32>,
}

struct Strings {
    size: (f32, f32),
    nodes: usize,
    /// `None` for a string at rest.
    waves: Vec<Option<Wave>>,
    last: Option<(f32, f32)>,
}

impl Strings {
    fn new(size: (f32, f32)) -> Strings {
        let count = ((size.0 - 1.0) / PITCH).ceil().max(0.0) as usize;
        Strings {
            size,
            nodes: (size.1 / GAP).ceil() as usize + 1,
            waves: (0..count).map(|_| None).collect(),
            last: None,
        }
    }

    /// Whether the move crossed a string.
    fn pluck(&mut self, x: f32, y: f32) -> bool {
        let Some((from_x, from_y)) = self.last.replace((x, y)).filter(|last| last.0 != x) else {
            return false;
        };
        let (lo, hi) = (from_x.min(x), from_x.max(x));
        let force = (x - from_x).signum() * (hi - lo).min(40.0) * 0.35;
        let first = ((lo - 1.0) / PITCH).ceil().max(0.0) as usize;
        let mut crossed = false;
        for i in first..self.waves.len() {
            let at_x = 1.0 + i as f32 * PITCH;
            if at_x > hi {
                break;
            }
            let at = from_y + (y - from_y) * (at_x - from_x) / (x - from_x);
            let n = self.nodes;
            let wave = self.waves[i].get_or_insert_with(|| Wave {
                off: vec![0.0; n],
                speed: vec![0.0; n],
            });
            // Both ends are held.
            for (j, speed) in wave.speed.iter_mut().enumerate().take(n.saturating_sub(1)).skip(1) {
                let g = (-(j as f32 * GAP - at).powi(2) / 1152.0).exp();
                if g > 0.01 {
                    *speed += force * g;
                }
            }
            crossed = true;
        }
        crossed
    }

    /// Advances one 60 Hz tick. False once every string is still.
    fn step(&mut self) -> bool {
        let inner = 1..self.nodes.saturating_sub(1);
        for held in &mut self.waves {
            let Some(Wave { off, speed }) = held else { continue };
            for j in inner.clone() {
                let pull = C2 * (off[j - 1] + off[j + 1] - 2.0 * off[j]);
                speed[j] = (speed[j] + pull - K * off[j]) * DAMP;
            }
            let mut energy = 0f32;
            for j in inner.clone() {
                off[j] = (off[j] + speed[j]).clamp(-28.0, 28.0);
                energy = energy.max(off[j].abs() + speed[j].abs());
            }
            if energy < 0.05 {
                *held = None;
            }
        }
        self.waves.iter().any(Option::is_some)
    }

    fn draw(&self, shape: Shape) -> Shape {
        let (w, h) = self.size;
        self.waves
            .iter()
            .enumerate()
            .fold(shape, |shape, (i, wave)| {
                let x = 1.0 + i as f32 * PITCH;
                let Some(wave) = wave else {
                    return shape.rect([x - 1.0, 0.0, 2.0, h], INK);
                };
                let path = (1..self.nodes).fold(Path::new().move_to([x, 0.0]), |path, j| {
                    path.line_to([x + wave.off[j], (j as f32 * GAP).min(h)])
                });
                shape.stroke_path(&path, 2.0, LineCap::Butt, INK)
            })
            .view_box(w, h)
    }
}

/// The strings while the pointer plays them. Its own thread moves them, so the
/// page is not built again for each frame.
struct Played {
    strings: Mutex<(Strings, bool)>,
    shape: LiveShape,
}

#[derive(Default)]
struct Stripes(Option<Arc<Played>>);

/// The stripes behind the whole window. Still ones are drawn afresh, so a
/// window made wider needs no pointer to fill.
pub fn view(app: &App) -> El {
    let size = app.window.get().size;
    let played = app.part::<Stripes>().and_then(|s| s.0.as_ref());
    let fits = |p: &&Arc<Played>| locked(p).0.size == size;
    match played.filter(fits) {
        Some(played) => canvas_live(&played.shape),
        None => canvas(Strings::new(size).draw(Shape::new())),
    }
    .absolute(0.0, 0.0)
    .size(size.0, size.1)
    .a11y_hidden()
}

fn locked(played: &Played) -> std::sync::MutexGuard<'_, (Strings, bool)> {
    played.strings.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The pointer moved over the page.
pub fn moved(app: &mut App, at: PointerEvent, tx: &mut Tx) {
    let facts = app.window.get();
    if facts.reduced_motion {
        return tx.live_only();
    }
    let held = &mut app.part_mut::<Stripes>().0;
    match held {
        Some(played) if locked(played).0.size == facts.size => tx.live_only(),
        _ => {
            let strings = Strings::new(facts.size);
            let shape = LiveShape::new(strings.draw(Shape::new()));
            let strings = Mutex::new((strings, false));
            *held = Some(Arc::new(Played { strings, shape }));
        }
    }
    let Some(played) = held.clone() else { return };
    let mut now = locked(&played);
    let crossed = now.0.pluck(at.x, at.y);
    if crossed && !now.1 {
        now.1 = true;
        drop(now);
        std::thread::spawn(move || ring(&played));
    }
}

/// Steps in fixed ticks, at most four at once, so the strings ring at one speed
/// however the machine keeps up. Ends once they are still.
fn ring(played: &Played) {
    let mut last = Instant::now();
    let mut owed = TICK;
    loop {
        let mut now = locked(played);
        let mut moving = true;
        for _ in 0..4 {
            if owed < TICK {
                break;
            }
            owed -= TICK;
            moving = now.0.step();
        }
        owed = owed.min(TICK);
        now.1 = moving;
        played.shape.update(|shape| now.0.draw(shape));
        drop(now);
        if !moving {
            return;
        }
        std::thread::sleep(TICK.saturating_sub(owed));
        owed += last.elapsed();
        last = Instant::now();
    }
}

/// The pointer left the window, so coming back in is not a crossing.
pub fn left(app: &mut App, tx: &mut Tx) {
    tx.live_only();
    if let Some(played) = &app.part_mut::<Stripes>().0 {
        locked(played).0.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stripe_every_6px_from_the_first_pixel() {
        assert_eq!(Strings::new((1200.0, 800.0)).waves.len(), 200);
        assert_eq!(Strings::new((1.0, 800.0)).waves.len(), 0);
        assert_eq!(Strings::new((2.0, 800.0)).waves.len(), 1);
    }

    #[test]
    fn crossing_plucks_only_what_was_crossed_and_it_settles() {
        let mut s = Strings::new((120.0, 240.0));
        assert!(!s.pluck(10.0, 100.0), "the first point crosses nothing");
        assert!(!s.pluck(10.0, 140.0), "nor does moving along a stripe");
        assert!(s.pluck(30.0, 140.0));
        let moving: Vec<_> = (0..s.waves.len()).filter(|&i| s.waves[i].is_some()).collect();
        assert_eq!(moving, [2, 3, 4], "x = 13, 19 and 25");
        s.step();
        let wave = s.waves[3].as_ref().unwrap();
        assert!(wave.off.iter().any(|o| *o > 0.5), "pushed the way the pointer went");
        assert_eq!((wave.off[0], wave.off[s.nodes - 1]), (0.0, 0.0), "held at both ends");
        let ticks = (0..5000).take_while(|_| s.step()).count();
        assert!(ticks > 60 && ticks < 4999, "{ticks}");
    }

    #[test]
    fn a_hard_throw_stays_within_28px() {
        let mut s = Strings::new((120.0, 240.0));
        for i in 0..40 {
            s.pluck(if i % 2 == 0 { 0.0 } else { 119.0 }, 120.0);
            s.pluck(60.0, 120.0);
            s.step();
        }
        let waves = s.waves.iter().flatten();
        assert!(waves.flat_map(|w| &w.off).all(|o| o.abs() <= 28.0));
    }
}
