//! Reads a two-finger swipe right off the wheel (`lib/swipeReply.ts`).
//!
//! It fires once, past a distance, and ignores the rest of the gesture. So
//! guessing where a gesture ends from its timing only ever costs a swipe that
//! does nothing, never one that fires twice.

/// A wheel this long after the last one starts a new gesture. Fingers and the
/// momentum after them both send at display rate.
pub const GESTURE_GAP_MS: f64 = 150.0;

/// Movement read before a gesture's axis is decided.
const AXIS: f32 = 8.0;

/// Rightward travel that fires the reply. A deliberate swipe on a Mac trackpad
/// sends 100 to 300, a nudge under 30.
pub const FIRE_TRAVEL: f32 = 70.0;

/// How far the message has slid when it fires.
pub const FIRE_OFFSET: f32 = 44.0;

/// What a swipe does to the message it started on.
#[derive(Clone, Debug, PartialEq)]
pub enum Step<T> {
    /// Gone this far right. Never negative.
    Move(T, f32),
    Fire(T),
    /// Back to rest: the gesture ended, fired or turned away.
    Settle(T),
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Undecided,
    Across,
}

struct Gesture<T> {
    /// What it would reply to, read once at its start.
    owner: Option<T>,
    last: f64,
    way: Way,
    across: f32,
    down: f32,
    travel: f32,
    moved: bool,
    /// Fired or refused: the rest of it is ignored.
    done: bool,
}

/// One gesture at a time.
pub struct Tracker<T>(Option<Gesture<T>>);

impl<T> Default for Tracker<T> {
    fn default() -> Self {
        Tracker(None)
    }
}

impl<T: Clone> Tracker<T> {
    /// A wheel at `t` milliseconds, `dx` positive for fingers moving right.
    pub fn wheel(&mut self, t: f64, dx: f32, dy: f32, owner: impl FnOnce() -> Option<T>) -> Vec<Step<T>> {
        let mut steps = Vec::new();
        if self.0.as_ref().is_some_and(|g| t - g.last > GESTURE_GAP_MS) {
            steps.extend(self.end());
        }
        let g = self.0.get_or_insert_with(|| {
            let owner = owner();
            Gesture {
                done: owner.is_none(),
                owner,
                last: t,
                way: Way::Undecided,
                across: 0.0,
                down: 0.0,
                travel: 0.0,
                moved: false,
            }
        });
        g.last = t;
        let Some(of) = g.owner.clone().filter(|_| !g.done) else {
            return steps;
        };
        g.across += dx.abs();
        g.down += dy.abs();
        g.travel = (g.travel + dx).max(0.0);
        if g.way == Way::Undecided {
            if g.across + g.down < AXIS {
                return steps;
            }
            // Twice as far across as down, so a scroll drifting sideways never
            // reads as a swipe.
            if g.across < 2.0 * g.down {
                g.done = true;
                return steps;
            }
            g.way = Way::Across;
        } else if g.down > (2.0 * AXIS).max(g.across / 2.0) {
            // Turned into a scroll partway.
            g.done = true;
            steps.extend(settle(g));
            return steps;
        }
        // A swipe left never leaves rest.
        if !g.moved && g.travel == 0.0 {
            return steps;
        }
        g.moved = true;
        steps.push(Step::Move(of.clone(), g.travel));
        if g.travel >= FIRE_TRAVEL {
            g.done = true;
            steps.push(Step::Fire(of));
            steps.extend(settle(g));
        }
        steps
    }

    /// Whether the gesture under way slides its message now.
    pub fn slides(&self) -> bool {
        self.0.as_ref().is_some_and(|g| g.moved && !g.done)
    }

    /// Whether it may still turn out a swipe, so a scroll goes on being one meanwhile.
    pub fn undecided(&self) -> bool {
        self.0.as_ref().is_some_and(|g| !g.done && g.way == Way::Undecided)
    }

    /// Whether the rest of it is a scroll's: it went down, or started on nothing.
    pub fn refused(&self) -> bool {
        self.0.as_ref().is_none_or(|g| g.done && g.way == Way::Undecided)
    }

    /// The gesture is over: its gap passed with no wheel.
    pub fn end(&mut self) -> Option<Step<T>> {
        settle(&mut self.0.take()?)
    }
}

fn settle<T: Clone>(g: &mut Gesture<T>) -> Option<Step<T>> {
    let moved = std::mem::take(&mut g.moved);
    g.owner.clone().filter(|_| moved).map(Step::Settle)
}

/// How far a message sits from rest at `travel`: straight to the fire point.
pub fn swipe_offset(travel: f32) -> f32 {
    travel.min(FIRE_TRAVEL) / FIRE_TRAVEL * FIRE_OFFSET
}

#[cfg(test)]
mod tests {
    use super::*;

    type Wheel = (f32, f32);

    /// Fingers, then momentum dying away, one wheel a 16ms frame.
    fn trackpad(fingers: Vec<Wheel>, momentum: Wheel, frames: i32) -> Vec<Wheel> {
        let slows = (1..=frames).map(|i| 0.88f32.powi(i));
        let after = slows.map(|k| (momentum.0 * k, momentum.1 * k));
        fingers.into_iter().chain(after).collect()
    }

    fn swipe(n: usize, dx: f32, dy: f32) -> Vec<Wheel> {
        vec![(dx, dy); n]
    }

    fn run(gestures: &[(f64, Vec<Wheel>)], owner: Option<char>) -> Vec<Step<char>> {
        let mut t = Tracker::default();
        let mut log = Vec::new();
        for (at, wheels) in gestures {
            for (i, (dx, dy)) in wheels.iter().enumerate() {
                log.extend(t.wheel(at + i as f64 * 16.0, *dx, *dy, || owner));
            }
        }
        log.extend(t.end());
        log
    }

    fn one(wheels: Vec<Wheel>) -> Vec<Step<char>> {
        run(&[(0.0, wheels)], Some('a'))
    }

    fn fires(log: &[Step<char>]) -> usize {
        log.iter().filter(|s| matches!(s, Step::Fire(_))).count()
    }

    #[test]
    fn fires_once_on_a_deliberate_swipe_right_then_springs_back() {
        let log = one(trackpad(swipe(12, 9.0, 0.0), (9.0, 0.0), 30));
        assert_eq!(fires(&log), 1);
        // Momentum after the fire moves nothing.
        assert_eq!(log[log.len() - 2..], [Step::Fire('a'), Step::Settle('a')]);
    }

    #[test]
    fn slides_and_springs_back_on_a_swipe_short_of_the_threshold() {
        let log = one(swipe(4, 8.0, 0.0));
        assert_eq!(fires(&log), 0);
        assert_eq!(log[log.len() - 2..], [Step::Move('a', 32.0), Step::Settle('a')]);
    }

    #[test]
    fn ignores_a_vertical_scroll_momentum_and_all() {
        assert_eq!(one(trackpad(swipe(20, 0.0, 14.0), (0.0, 30.0), 60)), []);
    }

    #[test]
    fn ignores_a_scroll_drifting_sideways() {
        // One across for every three down, plenty in total to fire if read as across.
        assert_eq!(one(trackpad(swipe(40, 4.0, 12.0), (6.0, 18.0), 60)), []);
    }

    #[test]
    fn refuses_a_diagonal_that_is_not_twice_as_far_across_as_down() {
        assert_eq!(fires(&one(swipe(30, 8.0, 5.0))), 0);
    }

    #[test]
    fn drops_a_swipe_that_turns_into_a_scroll_partway() {
        let mut wheels = swipe(3, 8.0, 0.0);
        wheels.extend(swipe(10, 1.0, 12.0));
        let log = one(wheels);
        assert_eq!(fires(&log), 0);
        assert_eq!(log.last(), Some(&Step::Settle('a')));
    }

    #[test]
    fn never_fires_on_a_swipe_left() {
        assert_eq!(one(trackpad(swipe(20, -10.0, 0.0), (-10.0, 0.0), 30)), []);
    }

    #[test]
    fn ignores_a_gesture_starting_where_nothing_takes_a_reply() {
        assert_eq!(run(&[(0.0, swipe(20, 10.0, 0.0))], None), []);
    }

    #[test]
    fn keeps_the_owner_it_started_on_whatever_passes_under_the_pointer() {
        let mut t = Tracker::default();
        let mut log = Vec::new();
        for i in 0..12 {
            let under = if i == 0 { 'a' } else { 'b' };
            log.extend(t.wheel(f64::from(i) * 16.0, 9.0, 0.0, || Some(under)));
        }
        let fired: Vec<_> = log.into_iter().filter(|s| matches!(s, Step::Fire(_))).collect();
        assert_eq!(fired, [Step::Fire('a')]);
    }

    #[test]
    fn takes_a_second_swipe_after_a_pause_as_a_gesture_of_its_own() {
        let first = swipe(12, 9.0, 0.0);
        let next = first.len() as f64 * 16.0 + GESTURE_GAP_MS + 1.0;
        let log = run(&[(0.0, first.clone()), (next, first)], Some('a'));
        assert_eq!(fires(&log), 2);
    }

    #[test]
    fn reads_a_vertical_scrolls_tail_drifting_sideways_as_part_of_that_scroll() {
        let mut wheels = trackpad(swipe(10, 0.0, 14.0), (0.0, 20.0), 20);
        wheels.extend(swipe(20, 9.0, 0.0));
        assert_eq!(one(wheels), []);
    }

    #[test]
    fn fires_at_the_threshold_not_before() {
        let log = one(swipe(8, 10.0, 0.0));
        let at = log.iter().position(|s| *s == Step::Fire('a')).expect("it fires");
        assert_eq!(log[at - 1], Step::Move('a', FIRE_TRAVEL));
        let short = |s: &Step<char>| matches!(s, Step::Move(_, d) if *d < FIRE_TRAVEL);
        assert!(log[..at - 1].iter().all(short));
    }

    #[test]
    fn a_message_slides_straight_to_the_fire_point_and_no_further() {
        assert_eq!(swipe_offset(35.0), 22.0);
        assert_eq!(swipe_offset(500.0), FIRE_OFFSET);
    }
}
