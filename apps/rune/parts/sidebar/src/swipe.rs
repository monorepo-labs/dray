//! A sideways two-finger swipe steps the project filter (`lib/swipe.ts`).

use rune::GesturePhase;

/// Whether a swipe can be told from a scroll, so hints name the gesture only
/// where it works. X11 reports two fingers with no phases, so where one starts
/// and lifts could only be guessed (#445).
pub const HAS_SWIPE: bool = cfg!(target_os = "macos");

/// Finger travel before a swipe takes its one step. Short nudges measured at
/// 17–29 and the shortest deliberate flick at about 40.
const DISTANCE: f32 = 30.0;

/// One gesture, whose first movement says which way it goes (`trackpad.rs`): a
/// scroll down the list that drifts sideways is never a swipe.
#[derive(Default)]
pub enum Swipe {
    /// None, or one that has stepped or is a scroll.
    #[default]
    Idle,
    Undecided,
    /// Sideways, and how far.
    Across(f32),
}

impl Swipe {
    /// The step this scroll completes: `1` is fingers moving left, the way a
    /// page moves forward. `dx` moves content right. Coasting after the fingers
    /// lift starts a gesture of its own, and is nobody's.
    pub fn step(&mut self, phase: GesturePhase, dx: f32, dy: f32, momentum: bool) -> Option<isize> {
        if momentum {
            return None;
        }
        match phase {
            GesturePhase::Began => *self = Swipe::Undecided,
            GesturePhase::Moved => {}
            _ => *self = Swipe::Idle,
        }
        if phase != GesturePhase::Moved {
            return None;
        }
        if matches!(self, Swipe::Undecided) && (dx != 0.0 || dy != 0.0) {
            *self = if dx.abs() > dy.abs() {
                Swipe::Across(0.0)
            } else {
                Swipe::Idle
            };
        }
        let Swipe::Across(travel) = self else { return None };
        *travel -= dx;
        let travel = *travel;
        if travel.abs() < DISTANCE {
            return None;
        }
        *self = Swipe::Idle;
        Some(if travel > 0.0 { 1 } else { -1 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(moves: &[(GesturePhase, f32)]) -> Vec<isize> {
        let mut swipe = Swipe::default();
        moves
            .iter()
            .filter_map(|&(phase, dx)| swipe.step(phase, dx, 0.0, false))
            .collect()
    }

    use GesturePhase::{Began, Ended, Moved};

    #[test]
    fn steps_once_however_far_the_fingers_go() {
        let far = [(Began, 0.0), (Moved, -20.0), (Moved, -20.0), (Moved, -90.0)];
        assert_eq!(run(&far), [1]);
        assert_eq!(run(&[(Began, 0.0), (Moved, 31.0), (Moved, 60.0)]), [-1]);
    }

    #[test]
    fn a_nudge_steps_nothing_and_does_not_add_up_across_swipes() {
        let nudge = [(Began, 0.0), (Moved, -29.0), (Ended, 0.0)];
        assert!(run(&[nudge, nudge].concat()).is_empty());
    }

    #[test]
    fn travel_outside_a_swipe_is_nobodys() {
        assert!(run(&[(Moved, -80.0)]).is_empty());
        assert!(run(&[(Began, 0.0), (Ended, 0.0), (Moved, -80.0)]).is_empty());
    }

    #[test]
    fn coasting_on_after_the_fingers_lift_is_no_second_swipe() {
        let mut swipe = Swipe::default();
        assert_eq!(swipe.step(Began, 0.0, 0.0, false), None);
        assert_eq!(swipe.step(Moved, -40.0, 0.0, false), Some(1));
        assert_eq!(swipe.step(Ended, 0.0, 0.0, false), None);
        assert_eq!(swipe.step(Began, 0.0, 0.0, true), None);
        assert_eq!(swipe.step(Moved, -40.0, 0.0, true), None);
    }

    #[test]
    fn a_scroll_that_drifts_sideways_is_no_swipe() {
        let mut swipe = Swipe::default();
        swipe.step(Began, 0.0, 0.0, false);
        assert_eq!(swipe.step(Moved, -1.0, 6.0, false), None);
        assert_eq!(swipe.step(Moved, -80.0, 0.0, false), None);
    }
}
