//! A CSS `transition` on opacity, for what is drawn outside Rune's own tree.

use rune::Easing;

/// Tailwind's `ease-out`.
pub const EASE_OUT: Easing = Easing::cubic(0.0, 0.0, 0.2, 1.0);

pub struct Fade {
    long: f64,
    curve: Easing,
    from: f64,
    to: f64,
    /// Seconds in, and how many this one takes.
    t: f64,
    takes: f64,
    /// Where a turn back would end, and how much of `long` this one was given.
    home: f64,
    much: f64,
}

impl Fade {
    pub const fn new(long: f64, curve: Easing) -> Fade {
        Fade {
            long,
            curve,
            from: 0.0,
            to: 0.0,
            t: 0.0,
            takes: 0.0,
            home: 0.0,
            much: 1.0,
        }
    }

    pub fn busy(&self) -> bool {
        self.t < self.takes
    }

    pub fn at(&self) -> f64 {
        self.from + (self.to - self.from) * self.done()
    }

    fn done(&self) -> f64 {
        if self.busy() {
            f64::from(self.curve.eval((self.t / self.takes) as f32))
        } else {
            1.0
        }
    }

    /// Heads for `to`. Turned back part way, it takes only as long as it had been going.
    pub fn aim(&mut self, to: f64) {
        if to == self.to {
            return;
        }
        let (now, done) = (self.at(), self.done());
        (self.home, self.much) = if self.busy() && to == self.home {
            (self.to, done * self.much + (1.0 - self.much))
        } else {
            (now, 1.0)
        };
        (self.from, self.to, self.t, self.takes) = (now, to, 0.0, self.long * self.much);
    }

    pub fn step(&mut self, dt: f64) {
        self.t = (self.t + dt).min(self.takes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_eases_out_and_ends() {
        let mut fade = Fade::new(0.9, EASE_OUT);
        fade.aim(1.0);
        fade.step(0.45);
        assert!(fade.at() > 0.8 && fade.busy());
        fade.step(0.45);
        assert_eq!((fade.at(), fade.busy()), (1.0, false));
    }

    #[test]
    fn turned_back_part_way_it_goes_from_where_it_is_in_less_time() {
        let mut fade = Fade::new(0.9, EASE_OUT);
        fade.aim(1.0);
        fade.step(0.1);
        let at = fade.at();
        fade.aim(0.0);
        assert!((fade.at() - at).abs() < 1e-9);
        assert!(fade.takes < 0.9 && (fade.takes - 0.9 * at).abs() < 1e-6);
        fade.step(0.9);
        assert_eq!(fade.at(), 0.0);
    }
}
