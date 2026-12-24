//! The thinking orb: a sphere of dots that says what kind of work is going on.

mod dots;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use rune::{Color, El, LiveRev, canvas_with_live, el};
use ui_theme::Theme;

use crate::clock::{self, Mover, Seen};
use crate::face::dash;
use dots::{Dots, next_move};

/// What an orb is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OrbState {
    Working,
    /// `working`, `gyro`: a tool or a subagent at it.
    Gyro,
    /// `idle`, `blink`: waiting on nothing in particular.
    Blink,
    Searching,
    /// `searching`, `lighthouse`: looking for a server.
    Lighthouse,
    /// `background`, `spiral`.
    Background,
    Waiting,
    Retrying,
    Reasoning,
    Compacting,
}

/// 20 frames a second: at 16 points it reads the same as 60. React waits 45ms and then
/// for the screen's next refresh, which comes to this at 60 and at 120Hz.
const GAP: f64 = 0.05;

/// The soonest an orb moves again when something else has the window drawing. At every
/// refresh, the one 50ms on lands a hair early as often as late.
const LEAST: f64 = 0.045;

/// How strong a dot too faint to see is drawn: no eye or 8-bit screen can tell, and Rune
/// would leave out a weaker one. While an orb keeps its number of dots Rune swaps those
/// alone; when the number changes it goes over every element in the window.
const FAINT: f32 = 0.001;

/// An orb to draw.
pub struct Orb {
    state: OrbState,
    size: f32,
    speed: f32,
    label: Option<String>,
    ink: Option<Color>,
}

impl Orb {
    /// An orb of this look.
    pub fn new(state: OrbState) -> Orb {
        Orb {
            state,
            size: 20.0,
            speed: 1.0,
            label: None,
            ink: None,
        }
    }

    /// How wide and high, in points: 20 unless said.
    pub fn size(self, size: f32) -> Orb {
        Orb { size, ..self }
    }

    /// How many times its own speed.
    pub fn speed(self, speed: f32) -> Orb {
        Orb { speed, ..self }
    }

    /// What it means, for a reader who cannot see it.
    pub fn label(self, label: impl Into<String>) -> Orb {
        Orb {
            label: Some(label.into()),
            ..self
        }
    }

    /// Another ink than the page's own.
    pub fn ink(self, ink: Color) -> Orb {
        Orb { ink: Some(ink), ..self }
    }

    /// The orb as an element.
    pub fn el(self, look: &Theme) -> El {
        let size = self.size;
        let ink = self.ink.unwrap_or(look.c.foreground);
        let orbs = Orbs::of(self.state, self.speed);
        let drawn = orbs.clone();
        let paper = canvas_with_live(&orbs.rev, move |_, _, mut drawing| {
            drawn.seen.paint();
            drawn.dots(size, |x, y, r, a| {
                drawing = dash(
                    std::mem::take(&mut drawing),
                    [[x, y]; 2],
                    2.0 * inked(r, clock::scale()),
                    ui_theme::fade(ink, a),
                );
            });
            drawing.view_box(size, size)
        });
        let orb = el()
            .key(format!("orb/{:?}/{size}", self.state))
            .size(size, size)
            .child(paper.size(size, size).a11y_hidden())
            .on_visible_any(move |on, tx| {
                if on {
                    orbs.seen.paint();
                    tx.wake_at(tx.clock());
                }
                tx.live_only();
            });
        match self.label {
            Some(label) => orb.role("image").label(label),
            None => orb.a11y_hidden(),
        }
    }
}

/// The radius to draw a dot of radius `r` at for it to lay down its own area of ink.
/// Rune fades an edge over a whole pixel, half of it outside, which on a dot this
/// small adds a quarter to the orb.
fn inked(r: f32, scale: f32) -> f32 {
    let area = (r * scale).powi(2);
    let whole = (area - 1.0 / 12.0).max(0.0).sqrt();
    // Under half a pixel the fade meets itself in the middle.
    let drawn = if whole < 0.5 { (3.0 * area).cbrt() - 0.5 } else { whole };
    drawn / scale
}

/// Every orb of one look and speed, on one clock so they stay in step.
struct Orbs {
    state: OrbState,
    speed: f64,
    rev: LiveRev,
    seen: Seen,
    /// Where the look is in its motion, in milliseconds, and when that was.
    t: Cell<f64>,
    last: Cell<f64>,
    due: Cell<f64>,
    /// The frame it asked for. Rune drops no wake once asked, so an early frame asks for
    /// the same one again.
    wake: Cell<f64>,
    dots: RefCell<HashMap<u32, Dots>>,
}

thread_local! {
    static LOOKS: RefCell<HashMap<(OrbState, u32), Weak<Orbs>>> = RefCell::default();
    /// Where each look's clock stopped, for the next orb of it to carry on from.
    static CLOCKS: RefCell<HashMap<(OrbState, u32), f64>> = RefCell::default();
}

impl Orbs {
    fn of(state: OrbState, speed: f32) -> Rc<Orbs> {
        let look = (state, speed.to_bits());
        LOOKS.with_borrow_mut(|all| {
            if let Some(orbs) = all.get(&look).and_then(Weak::upgrade) {
                return orbs;
            }
            let orbs = Rc::new(Orbs {
                state,
                speed: speed as f64,
                rev: LiveRev::new(),
                seen: Seen::default(),
                t: Cell::new(CLOCKS.with_borrow(|t| t.get(&look).copied().unwrap_or_default())),
                last: Cell::new(clock::now()),
                due: Cell::new(clock::now()),
                wake: Cell::new(clock::now()),
                dots: RefCell::default(),
            });
            clock::join(&(orbs.clone() as Rc<dyn Mover>));
            all.insert(look, Rc::downgrade(&orbs));
            orbs
        })
    }

    /// Each dot as it is painted: where, how big and how strong. Always as many.
    fn dots(&self, size: f32, mut dot: impl FnMut(f32, f32, f32, f32)) {
        let mut kept = self.dots.borrow_mut();
        let dots = kept
            .entry(size.to_bits())
            .or_insert_with(|| Dots::new(self.state, size as f64));
        dots.at(self.t.get(), |d| {
            let a = if d.a < 0.005 { FAINT } else { d.a.min(1.0) as f32 };
            // Smaller than this renders as a grey haze.
            dot(d.x as f32, d.y as f32, d.r.max(0.45) as f32, a);
        });
    }
}

/// Where a look at `t` is `gap` milliseconds later. A gap is capped, so a look nobody had
/// in view carries on instead of jumping. A still one's wait is skipped whole and no
/// further, or it would drift.
fn advance(state: OrbState, t: f64, gap: f64, speed: f64) -> f64 {
    match next_move(state, t) {
        Some(next) => (t + gap * speed).min(next),
        None => t + gap.min(100.0) * speed,
    }
}

impl Drop for Orbs {
    fn drop(&mut self) {
        CLOCKS.with_borrow_mut(|t| t.insert((self.state, (self.speed as f32).to_bits()), self.t.get()));
    }
}

impl Mover for Orbs {
    fn tick(&self, now: f64) -> Option<f64> {
        if clock::reduced() {
            return None;
        }
        if let Some(again) = self.seen.off(now) {
            return Some(again);
        }
        if now < self.due.get() {
            return Some(self.wake.get());
        }
        let (t, gap) = (self.t.get(), (now - self.last.get()).max(0.0) * 1000.0);
        self.t.set(advance(self.state, t, gap, self.speed));
        self.last.set(now);
        let rest = next_move(self.state, self.t.get()).map_or(0.0, |next| (next - self.t.get()) / self.speed / 1000.0);
        self.due.set(now + rest.max(LEAST));
        self.wake.set(now + rest.max(GAP));
        self.redraw();
        Some(self.wake.get())
    }

    fn redraw(&self) {
        self.seen.ask(clock::now());
        self.rev.bump();
    }
}

#[cfg(test)]
pub(crate) mod tests;
