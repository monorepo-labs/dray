//! The clock every face and orb moves on. The window hands it each frame's time, and
//! it asks for the next frame only while something on screen moves. Nothing here
//! rebuilds a view.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use rune::Tx;

/// Something drawn that moves on its own.
pub(crate) trait Mover {
    /// Moves on to `now`, and says when it wants its next frame: `now` for the very
    /// next one, none to rest.
    fn tick(&self, now: f64) -> Option<f64>;
    /// Draws again as it stands.
    fn redraw(&self);
}

thread_local! {
    static NOW: Cell<f64> = const { Cell::new(0.0) };
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static REDUCED: Cell<bool> = const { Cell::new(false) };
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
    static MOVERS: RefCell<Vec<Weak<dyn Mover>>> = const { RefCell::new(Vec::new()) };
}

/// The window's clock at this frame, in seconds. What a face's `clock` is given in.
pub fn now() -> f64 {
    NOW.get()
}

pub(crate) fn scale() -> f32 {
    SCALE.get()
}

pub(crate) fn reduced() -> bool {
    REDUCED.get()
}

pub(crate) fn join(mover: &Rc<dyn Mover>) {
    MOVERS.with_borrow_mut(|all| all.push(Rc::downgrade(mover)));
}

/// Moves every face and orb on to this frame, from the window's `poll`.
pub fn tick(clock: f64, tx: &mut Tx) {
    NOW.set(clock);
    SCALE.set(tx.scale());
    if HIDDEN.get() {
        return;
    }
    MOVERS.with_borrow_mut(|all| all.retain(|m| m.strong_count() > 0));
    // Out of the borrow, since a mover may draw.
    let movers: Vec<_> = MOVERS.with_borrow(|all| all.iter().filter_map(Weak::upgrade).collect());
    let next = movers.iter().filter_map(|m| m.tick(clock)).reduce(f64::min);
    if let Some(due) = next {
        tx.wake_at(due);
    }
}

/// Whether the window is off screen: hidden, minimised, or covered whole. Nothing
/// here moves then, and it carries on where it stopped once the window is back.
pub fn hide(on: bool, tx: &mut Tx) {
    if HIDDEN.replace(on) && !on {
        tx.wake_at(tx.clock());
    }
}

/// Whether the reader asked for less motion: then nothing here moves.
pub fn reduce_motion(on: bool) {
    if REDUCED.replace(on) != on {
        for mover in MOVERS.with_borrow(|all| all.iter().filter_map(Weak::upgrade).collect::<Vec<_>>()) {
            mover.redraw();
        }
    }
}

/// How long a mover nobody saw painted waits before it tries again.
const UNSEEN: f64 = 1.0;
/// How long a paint may take to come. Drawing with the processor, Rune may poll again
/// before it, and one taken for unseen then would miss the next frame.
const COMES: f64 = 0.05;

/// Whether a mover is on screen: whatever it asked to be drawn was drawn. An element is
/// told when it comes into view but not when it is taken off the page, so what is
/// painted is the only sure sign.
pub(crate) struct Seen {
    painted: Cell<bool>,
    asked: Cell<f64>,
}

impl Default for Seen {
    fn default() -> Seen {
        Seen {
            painted: Cell::new(true),
            asked: Cell::new(f64::NEG_INFINITY),
        }
    }
}

impl Seen {
    /// It was drawn, so it is on screen.
    pub fn paint(&self) {
        self.painted.set(true);
    }

    /// It asked to be drawn.
    pub fn ask(&self, now: f64) {
        self.painted.set(false);
        self.asked.set(now);
    }

    /// When to look again, for one off screen. None while it is on.
    pub fn off(&self, now: f64) -> Option<f64> {
        let since = now - self.asked.get();
        if self.painted.get() || since <= 0.0 || since >= UNSEEN {
            return None;
        }
        Some(if since < COMES { now } else { self.asked.get() + UNSEEN })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paint_still_to_come_is_waited_for() {
        let seen = Seen::default();
        seen.ask(1.0);
        assert_eq!(seen.off(1.0), None, "the frame it asked in");
        assert_eq!(seen.off(1.002), Some(1.002), "polled again before the paint");
        seen.paint();
        assert_eq!(seen.off(1.016), None);
    }

    #[test]
    fn one_never_painted_rests_for_a_second() {
        let seen = Seen::default();
        seen.ask(1.0);
        assert_eq!(seen.off(1.1), Some(2.0));
        assert_eq!(seen.off(2.0), None, "it tries again");
    }
}
