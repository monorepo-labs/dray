//! A sideways two-finger swipe steps the project filter (`lib/swipe.ts`).

use rune::GesturePhase;

/// Whether a swipe can be told from a scroll, so hints name the gesture only
/// where it works. X11 reports two fingers with no phases, so where one starts
/// and lifts could only be guessed (#445).
pub const HAS_SWIPE: bool = cfg!(target_os = "macos");

/// Finger travel before a swipe takes its one step. Short nudges measured at
/// 17–29 and the shortest deliberate flick at about 40.
const DISTANCE: f32 = 30.0;

/// Travel so far. `None` is a swipe that has stepped, or none at all.
#[derive(Default)]
pub struct Swipe(Option<f32>);

impl Swipe {
    /// The step this scroll completes: `1` is fingers moving left, the way a
    /// page moves forward. `dx` moves content right.
    pub fn step(&mut self, phase: GesturePhase, dx: f32) -> Option<isize> {
        match phase {
            GesturePhase::Began => self.0 = Some(0.0),
            GesturePhase::Moved => {}
            _ => {
                self.0 = None;
                return None;
            }
        }
        let travel = self.0? - dx;
        self.0 = Some(travel);
        if travel.abs() < DISTANCE {
            return None;
        }
        self.0 = None;
        Some(if travel > 0.0 { 1 } else { -1 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(moves: &[(GesturePhase, f32)]) -> Vec<isize> {
        let mut swipe = Swipe::default();
        moves.iter().filter_map(|&(phase, dx)| swipe.step(phase, dx)).collect()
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
}
