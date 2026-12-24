//! One number moving as a CSS transition moves it, off the frame's clock, so a
//! picture can be taken at any moment of it.

use rune::Easing;

/// How a move is timed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    /// Seconds, both of them.
    pub lasts: f32,
    pub delay: f32,
    pub easing: Easing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    from: f32,
    to: f32,
    timing: Timing,
    /// Where turning back would lead, and how much of a whole way this one is.
    back: f32,
    part: f32,
    /// The clock it set off at. `None` until the first frame that draws it.
    began: Option<f64>,
    moving: bool,
}

impl Tween {
    /// One at rest.
    pub fn rest(at: f32) -> Tween {
        let timing = Timing {
            lasts: 0.0,
            delay: 0.0,
            easing: Easing::cubic(0.0, 0.0, 1.0, 1.0),
        };
        Tween {
            from: at,
            to: at,
            timing,
            back: at,
            part: 1.0,
            began: None,
            moving: false,
        }
    }

    /// Heads for `to` from wherever it is, as a CSS transition does: one turned
    /// back midway takes only as long as the way it had come.
    pub fn go(&mut self, to: f32, timing: Timing, clock: f64) {
        if to == self.to {
            return;
        }
        let (back, part) = if self.moving && to == self.back {
            let part = self.along(clock) * self.part + 1.0 - self.part;
            (self.to, part.abs().min(1.0))
        } else {
            (self.at(clock), 1.0)
        };
        self.head(to, timing, clock);
        (self.back, self.part) = (back, part);
        self.timing.lasts *= part;
    }

    /// Heads for `to` from wherever it is, on exactly this timing.
    pub fn head(&mut self, to: f32, timing: Timing, clock: f64) {
        if to != self.to {
            let from = self.at(clock);
            *self = Tween {
                from,
                to,
                timing,
                back: from,
                part: 1.0,
                began: None,
                moving: true,
            };
        }
    }

    /// How much of the way is behind it, eased.
    fn along(&self, clock: f64) -> f32 {
        let t = self.began.map_or(0.0, |began| (clock - began) as f32) - self.timing.delay;
        let along = (t / self.timing.lasts.max(f32::EPSILON)).clamp(0.0, 1.0);
        self.timing.easing.eval(along)
    }

    /// Where it is.
    pub fn at(&self, clock: f64) -> f32 {
        if !self.moving {
            return self.to;
        }
        self.from + (self.to - self.from) * self.along(clock)
    }

    /// Where it is heading.
    pub fn to(&self) -> f32 {
        self.to
    }

    /// Whether it is still on its way.
    pub fn moving(&self) -> bool {
        self.moving
    }

    /// A frame is about to be drawn at `clock`. Answers whether it shows anything
    /// the last one did not.
    pub fn frame(&mut self, clock: f64) -> bool {
        if !self.moving {
            return false;
        }
        let began = *self.began.get_or_insert(clock);
        self.moving = clock - began < f64::from(self.timing.delay + self.timing.lasts);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: Timing = Timing {
        lasts: 1.0,
        delay: 0.5,
        easing: Easing::cubic(0.0, 0.0, 1.0, 1.0),
    };

    #[test]
    fn it_waits_out_its_delay_then_moves_and_stops() {
        let mut it = Tween::rest(0.0);
        assert!(!it.frame(0.0));
        it.go(10.0, LINE, 0.0);
        // It sets off with the first frame that draws it, however late that is.
        assert!(it.frame(4.0));
        assert_eq!(it.at(4.4), 0.0);
        assert!((it.at(5.0) - 5.0).abs() < 0.05);
        assert!(it.frame(5.5) && !it.moving() && !it.frame(6.0));
        assert_eq!(it.at(5.5), 10.0);
    }

    #[test]
    fn a_new_goal_is_reached_from_where_it_is() {
        let mut it = Tween::rest(0.0);
        it.go(10.0, LINE, 0.0);
        it.frame(0.0);
        it.go(0.0, LINE, 1.0);
        assert!((it.at(1.0) - 5.0).abs() < 0.05);
        // The goal it has already is not a new one.
        it.frame(1.0);
        it.go(0.0, LINE, 1.6);
        assert!(it.at(1.9) < 4.0);
    }

    #[test]
    fn turned_back_midway_it_takes_as_long_as_it_had_come() {
        const NOW: Timing = Timing { delay: 0.0, ..LINE };
        let mut it = Tween::rest(0.0);
        it.go(10.0, NOW, 0.0);
        it.frame(0.0);
        it.go(0.0, NOW, 0.25);
        it.frame(0.25);
        assert!((it.at(0.375) - 1.25).abs() < 0.05);
        // And on again: what is left of that way, on top of what it never went.
        it.go(10.0, NOW, 0.375);
        it.frame(0.375);
        assert!(it.frame(1.2) && it.moving());
        assert!(it.frame(1.26) && !it.moving());
        // One that must keep its own timing does.
        it.head(0.0, NOW, 2.0);
        it.frame(2.0);
        it.head(10.0, NOW, 2.25);
        it.frame(2.25);
        it.frame(3.2);
        assert!(it.moving());
    }
}
