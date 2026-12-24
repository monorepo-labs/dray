//! A sideways two-finger swipe steps the project filter (`lib/swipe.ts`).

use rune::{El, GesturePhase, Tx, WheelEvent};
use ui_base::App;

use crate::filter;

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
    /// None, or a scroll.
    #[default]
    Idle,
    Undecided,
    /// Sideways, and how far. `None` once it has stepped.
    Across(Option<f32>),
}

impl Swipe {
    /// Whether the gesture is ours, and the step this scroll completes: `1` is
    /// fingers moving left, the way a page moves forward. `dx` moves content
    /// right. Coasting after the fingers lift is a gesture of its own, and
    /// nobody's.
    ///
    /// Ours from the first sideways movement until the fingers lift. Rune gives
    /// the rest of a gesture to scrolling the moment it is turned down.
    pub fn step(&mut self, e: WheelEvent) -> (bool, Option<isize>) {
        if e.momentum {
            return (false, None);
        }
        if e.phase == GesturePhase::Began {
            *self = Swipe::Undecided;
        }
        if matches!(self, Swipe::Undecided) && (e.dx != 0.0 || e.dy != 0.0) {
            let across = e.dx.abs() > e.dy.abs();
            *self = if across { Swipe::Across(Some(0.0)) } else { Swipe::Idle };
        }
        if !matches!(e.phase, GesturePhase::Began | GesturePhase::Moved) {
            return (matches!(std::mem::take(self), Swipe::Across(_)), None);
        }
        let Swipe::Across(travel) = self else {
            return (false, None);
        };
        let mut step = None;
        if let Some(gone) = travel.as_mut().filter(|_| e.phase == GesturePhase::Moved) {
            *gone -= e.dx;
            if gone.abs() >= DISTANCE {
                step = Some(if *gone > 0.0 { 1 } else { -1 });
                *travel = None;
            }
        }
        (true, step)
    }
}

/// Steps the project filter when fingers swipe sideways over `column`.
pub fn swipeable(column: El) -> El {
    column.on_wheel(|app: &mut App, e: WheelEvent, tx: &mut Tx| {
        let (ours, step) = app.part_mut::<filter::Filter>().swipe.step(e);
        if let Some(delta) = step {
            filter::step(app, delta, tx);
        }
        ours
    })
}

#[cfg(test)]
mod tests {
    use GesturePhase::{Began, Ended, Moved};
    use rune::{Cx, Env, Runtime, col, el};
    use ui_base::fixture::{DRAY, SITE};

    use super::*;
    use crate::scope;

    fn run(moves: &[(GesturePhase, f32)]) -> Vec<isize> {
        let mut swipe = Swipe::default();
        let event = |&(phase, dx): &(GesturePhase, f32)| WheelEvent::new(dx, 0.0).phase(phase);
        moves.iter().filter_map(|m| swipe.step(event(m)).1).collect()
    }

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

    const TALL: f32 = 2000.0;

    /// A list that scrolls, in the sidebar's column, as a real gesture meets it.
    fn window() -> Runtime<App> {
        fn view(_: &App, _: &mut Cx<App>) -> El {
            let list = col().key("list").scroll(Default::default()).grow(1.0).min_h(0.0);
            let list = list.child(el().key("row").h(TALL).w_full());
            swipeable(col().key("sidebar").size(240.0, 400.0).child(list))
        }
        let app = crate::filter::tests::app();
        let mut rt = Runtime::new(app, view, (240.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    /// One delta a frame, as a trackpad sends them, and the filter it leaves.
    fn gesture(rt: &mut Runtime<App>, momentum: bool, moves: &[(GesturePhase, f32, f32)]) -> Option<String> {
        for &(phase, dx, dy) in moves {
            let e = WheelEvent::new(dx, dy).at(100.0, 200.0).phase(phase);
            rt.wheel_event(e.precise(true).momentum(momentum));
            rt.frame(0.016);
        }
        rt.state.prefs.str(scope::FILTER).map(str::to_string)
    }

    fn scrolled(rt: &Runtime<App>) -> bool {
        let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("row"));
        row.expect("drawn").rect[1] < 0.0
    }

    #[test]
    fn a_swipe_made_of_small_movements_steps_the_filter_once() {
        let mut rt = window();
        let mut swipe = vec![(Began, 0.0, 0.0)];
        swipe.extend([(Moved, -6.0, 1.0); 12]);
        swipe.push((Ended, 0.0, 0.0));
        assert_eq!(gesture(&mut rt, false, &swipe).as_deref(), Some(DRAY));
        let coast = [(Began, -9.0, 0.0), (Moved, -40.0, 0.0), (Ended, 0.0, 0.0)];
        assert_eq!(
            gesture(&mut rt, true, &coast).as_deref(),
            Some(DRAY),
            "coasting is no swipe"
        );
        assert_eq!(gesture(&mut rt, false, &swipe).as_deref(), Some(SITE));
        assert!(!scrolled(&rt));
    }

    #[test]
    fn a_gesture_that_begins_moving_is_a_swipe_all_the_same() {
        let mut rt = window();
        let swipe = [(Began, -2.0, 0.0), (Moved, -20.0, 0.0), (Moved, -20.0, 0.0)];
        assert_eq!(gesture(&mut rt, false, &swipe).as_deref(), Some(DRAY));
    }

    #[test]
    fn a_scroll_that_drifts_sideways_scrolls_and_never_steps() {
        let mut rt = window();
        let drift = [
            (Began, 0.0, 0.0),
            (Moved, -1.0, -6.0),
            (Moved, -80.0, -6.0),
            (Moved, -80.0, 0.0),
        ];
        assert_eq!(gesture(&mut rt, false, &drift), None);
        assert!(scrolled(&rt));
    }
}
