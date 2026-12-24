use rune::{GesturePhase, WheelEvent};

/// Whether a swipe can be told from a scroll, so hints name the gesture only
/// where it works. X11 reports two fingers with no phases, so where one starts
/// and lifts could only be guessed (#445).
pub const HAS_SWIPE: bool = cfg!(target_os = "macos");

/// Finger travel before a swipe takes its one step. Short nudges measured at
/// 17–29 and the shortest deliberate flick at about 40.
const DISTANCE: f32 = 30.0;

/// One two-finger gesture (`lib/swipe.ts`), whose first movement says which way
/// it goes (`trackpad.rs`): a scroll that drifts sideways later is never a swipe.
#[derive(Debug, Default)]
pub enum Swipe {
    /// None, or a scroll.
    #[default]
    Idle,
    Undecided,
    /// Sideways, and how far. `None` once it has stepped.
    Across(Option<f32>),
}

impl Swipe {
    /// Whether the gesture is ours, for `on_wheel` to answer, and the step this
    /// movement completes: `1` is fingers moving left, as a page moves forward.
    ///
    /// Ours from the first sideways movement until the fingers lift, since Rune
    /// gives the rest of a gesture to scrolling the moment it is turned down.
    pub fn step(&mut self, e: WheelEvent) -> (bool, Option<isize>) {
        if e.momentum || !e.precise {
            return (false, None);
        }
        if e.phase == GesturePhase::Began {
            *self = Swipe::Undecided;
        }
        if matches!(self, Swipe::Undecided) && (e.dx != 0.0 || e.dy != 0.0) {
            let across = e.dx.abs() > e.dy.abs();
            *self = if across { Swipe::Across(Some(0.0)) } else { Swipe::Idle };
        }
        if e.phase == GesturePhase::Ended {
            return (matches!(std::mem::take(self), Swipe::Across(_)), None);
        }
        let Swipe::Across(travel) = self else {
            return (false, None);
        };
        let gone = travel.map(|t| t - e.dx);
        *travel = gone.filter(|t| t.abs() < DISTANCE);
        let step = gone.filter(|t| t.abs() >= DISTANCE);
        (true, step.map(|t| if t > 0.0 { 1 } else { -1 }))
    }
}

#[cfg(test)]
mod tests {
    use GesturePhase::{Began, Ended, Moved};

    use super::*;

    /// What each movement answers: whether it is ours, and its step.
    fn run(moves: &[(GesturePhase, f32, f32)]) -> Vec<(bool, Option<isize>)> {
        let mut swipe = Swipe::default();
        let event = |&(phase, dx, dy): &_| WheelEvent::new(dx, dy).phase(phase).precise(true);
        moves.iter().map(|m| swipe.step(event(m))).collect()
    }

    #[test]
    fn a_swipe_is_ours_to_the_end_and_steps_once() {
        let far = [
            (Began, 0.0, 0.0),
            (Moved, -20.0, 3.0),
            (Moved, -20.0, 40.0),
            (Moved, -90.0, 0.0),
            (Ended, 0.0, 0.0),
        ];
        let ours = [(false, None), (true, None), (true, Some(1)), (true, None), (true, None)];
        assert_eq!(run(&far), ours);
        assert_eq!(run(&[(Began, 0.0, 0.0), (Moved, 31.0, 0.0)])[1], (true, Some(-1)));
    }

    #[test]
    fn a_scroll_that_drifts_sideways_is_never_ours() {
        let drift = [
            (Began, 0.0, 0.0),
            (Moved, -1.0, -6.0),
            (Moved, -80.0, 0.0),
            (Ended, 0.0, 0.0),
        ];
        assert_eq!(run(&drift), [(false, None); 4]);
    }

    #[test]
    fn a_nudge_does_not_add_up_across_swipes() {
        let nudge = [(Began, 0.0, 0.0), (Moved, -29.0, 0.0), (Ended, 0.0, 0.0)];
        assert!(run(&[nudge, nudge].concat()).iter().all(|(_, step)| step.is_none()));
    }

    #[test]
    fn coasting_a_mouse_wheel_and_a_gesture_begun_elsewhere_are_not_swipes() {
        let mut swipe = Swipe::default();
        let flick = WheelEvent::new(-80.0, 0.0).phase(Began);
        assert_eq!(swipe.step(flick.precise(true).momentum(true)), (false, None));
        assert_eq!(swipe.step(flick.precise(false)), (false, None));
        assert_eq!(swipe.step(flick.phase(Moved).precise(true)), (false, None));
    }
}
