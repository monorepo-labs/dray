//! The modifier tap and the pen's Shift, read the same way off X11's raw
//! events and Windows' low-level hooks: each platform hands over key codes and
//! says which key is the reader's, and these decide.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The Mac's window for a tap: down and up within it, nothing pressed between.
pub const TAP: Duration = Duration::from_millis(400);

/// What a key is to the pen: Shift arms it, any other modifier with Shift is
/// a chord and draws nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Shift,
    Modifier,
    Other,
}

/// Whether Shift alone is held, which arms the pen while dictating: any
/// other modifier with it is a chord and draws nothing. Answers a change.
#[derive(Default)]
pub struct Pen {
    shift: HashMap<u32, ()>,
    others: HashMap<u32, ()>,
    armed: bool,
}

impl Pen {
    pub fn press(&mut self, code: u32, kind: Kind) -> Option<bool> {
        match kind {
            Kind::Shift => {
                self.shift.insert(code, ());
            }
            Kind::Modifier => {
                self.others.insert(code, ());
            }
            Kind::Other => {}
        }
        self.settle()
    }

    pub fn release(&mut self, code: u32) -> Option<bool> {
        self.shift.remove(&code);
        self.others.remove(&code);
        self.settle()
    }

    fn settle(&mut self) -> Option<bool> {
        let armed = !self.shift.is_empty() && self.others.is_empty();
        (armed != self.armed).then(|| {
            self.armed = armed;
            armed
        })
    }
}

/// What a key or click did to the reader's key alone: pressed it, let it go
/// quickly (a tap) or after a while (a hold's end), or broke it with a chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Down,
    Tap,
    Held,
    Broken,
}

/// A key held longer than this is taken to have been released unseen, so one
/// lost release can never stop every tap after it.
const STALE: Duration = Duration::from_secs(30);

/// One tap's progress: when the reader's key went down, and every key and
/// button held, so the key pressed while Shift or a drag is already down is a
/// chord and no tap.
#[derive(Default)]
pub struct Tap {
    down: Option<Instant>,
    held: HashMap<u32, (bool, Instant)>,
    buttons: HashMap<u32, Instant>,
}

impl Tap {
    /// `Down` for the reader's key pressed alone, `Broken` for a press that
    /// spoils one already down.
    pub fn press(&mut self, code: u32, ours: bool, repeat: bool, at: Instant) -> Option<Edge> {
        if repeat {
            return None;
        }
        self.held.retain(|_, (_, since)| at.duration_since(*since) < STALE);
        self.buttons.retain(|_, since| at.duration_since(*since) < STALE);
        // Left then right of the same key keeps the first down's time.
        let alone = self.buttons.is_empty() && self.held.values().all(|(ours, _)| *ours);
        self.held.insert(code, (ours, at));
        let was = self.down;
        self.down = if ours && alone { self.down.or(Some(at)) } else { None };
        match (was, self.down) {
            (None, Some(_)) => Some(Edge::Down),
            (Some(_), None) => Some(Edge::Broken),
            _ => None,
        }
    }

    /// `Tap` where this release ends a tap, `Held` where it ends the key held
    /// alone for longer, `Broken` where another key's release spoils one.
    pub fn release(&mut self, code: u32, ours: bool, at: Instant) -> Option<Edge> {
        self.held.remove(&code);
        let down = self.down.take()?;
        if !ours {
            return Some(Edge::Broken);
        }
        Some(if at.duration_since(down) < TAP { Edge::Tap } else { Edge::Held })
    }

    /// A press or release of a pointer button, or a scroll; a press rules the
    /// tap out, and is `Broken` where one was down.
    pub fn button(&mut self, button: u32, pressed: bool, at: Instant) -> Option<Edge> {
        if pressed {
            self.buttons.insert(button, at);
            return self.down.take().map(|_| Edge::Broken);
        }
        self.buttons.remove(&button);
        None
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    const CTRL: u32 = 37;
    const SHIFT: u32 = 50;
    const C: u32 = 54;

    #[test]
    fn a_quick_bare_press_is_a_tap() {
        let (mut tap, t) = (Tap::default(), Instant::now());
        tap.press(CTRL, true, false, t);
        assert_eq!(Some(Edge::Tap), tap.release(CTRL, true, after(t, 120)));
    }

    #[test]
    fn a_hold_is_no_tap() {
        let (mut tap, t) = (Tap::default(), Instant::now());
        tap.press(CTRL, true, false, t);
        assert_eq!(tap.release(CTRL, true, after(t, 600)), Some(Edge::Held));
    }

    #[test]
    fn a_chord_is_no_tap() {
        let (mut tap, t) = (Tap::default(), Instant::now());
        tap.press(CTRL, true, false, t);
        tap.press(C, false, false, after(t, 50));
        tap.release(C, false, after(t, 80));
        assert_ne!(Some(Edge::Tap), tap.release(CTRL, true, after(t, 100)));
    }

    #[test]
    fn a_key_already_held_makes_a_chord() {
        let (mut tap, t) = (Tap::default(), Instant::now());
        tap.press(SHIFT, false, false, t);
        tap.press(CTRL, true, false, after(t, 50));
        assert_ne!(Some(Edge::Tap), tap.release(CTRL, true, after(t, 100)));
    }

    #[test]
    fn a_key_held_past_stale_is_forgotten() {
        let (mut tap, t) = (Tap::default(), Instant::now());
        tap.press(SHIFT, false, false, t);
        tap.press(CTRL, true, false, after(t, 31_000));
        assert_eq!(Some(Edge::Tap), tap.release(CTRL, true, after(t, 31_100)));
    }

    #[test]
    fn a_click_between_is_no_tap() {
        let (mut tap, t) = (Tap::default(), Instant::now());
        tap.press(CTRL, true, false, t);
        tap.button(1, true, after(t, 50));
        tap.button(1, false, after(t, 80));
        assert_ne!(Some(Edge::Tap), tap.release(CTRL, true, after(t, 100)));
    }

    #[test]
    fn a_button_already_held_makes_a_chord() {
        let (mut tap, t) = (Tap::default(), Instant::now());
        tap.button(1, true, t);
        tap.press(CTRL, true, false, after(t, 50));
        assert_ne!(Some(Edge::Tap), tap.release(CTRL, true, after(t, 100)));
        tap.button(1, false, after(t, 150));
        tap.press(CTRL, true, false, after(t, 200));
        assert_eq!(Some(Edge::Tap), tap.release(CTRL, true, after(t, 250)));
    }

    #[test]
    fn key_repeat_keeps_the_first_down() {
        let (mut tap, t) = (Tap::default(), Instant::now());
        tap.press(CTRL, true, false, t);
        tap.press(CTRL, true, true, after(t, 500));
        assert_ne!(Some(Edge::Tap), tap.release(CTRL, true, after(t, 550)));
    }

    #[test]
    fn a_release_with_nothing_down_is_no_tap() {
        let mut tap = Tap::default();
        assert_ne!(Some(Edge::Tap), tap.release(CTRL, true, Instant::now()));
    }

    #[test]
    fn a_hold_is_down_then_held_and_a_chord_breaks_it() {
        let (mut tap, t) = (Tap::default(), Instant::now());
        assert_eq!(tap.press(CTRL, true, false, t), Some(Edge::Down));
        assert_eq!(tap.press(CTRL, true, true, after(t, 450)), None);
        assert_eq!(tap.release(CTRL, true, after(t, 900)), Some(Edge::Held));
        assert_eq!(tap.press(CTRL, true, false, after(t, 1000)), Some(Edge::Down));
        assert_eq!(tap.press(C, false, false, after(t, 1500)), Some(Edge::Broken));
        assert_eq!(tap.release(C, false, after(t, 1550)), None);
        assert_eq!(tap.release(CTRL, true, after(t, 1600)), None);
        assert_eq!(tap.press(CTRL, true, false, after(t, 2000)), Some(Edge::Down));
        // A scroll is a button press on X11, and spoils a hold as a click does.
        assert_eq!(tap.button(4, true, after(t, 2500)), Some(Edge::Broken));
    }

    #[test]
    fn shift_alone_arms_the_pen() {
        let mut pen = Pen::default();
        assert_eq!(pen.press(SHIFT, Kind::Shift), Some(true));
        assert_eq!(pen.press(CTRL, Kind::Modifier), Some(false));
        assert_eq!(pen.release(CTRL), Some(true));
        assert_eq!(pen.press(C, Kind::Other), None);
        assert_eq!(pen.release(SHIFT), Some(false));
    }
}
