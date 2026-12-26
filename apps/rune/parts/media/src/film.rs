//! The player behind a recording: Rune's own, and in tests one that decodes nothing.
//! Rune gives a headless decode a fixed number of seconds, then fails the clip for
//! good, so on a busy machine a test over a real file lost its player.

#[cfg(not(test))]
pub use rune::Player;
#[cfg(test)]
pub use stand_in::Player;

use rune::{El, SurfaceFit};
#[cfg(test)]
pub use stand_in::{has_frame, rest};
use ui_pictures::Clip;
#[cfg(not(test))]
pub use ui_pictures::{has_frame, rest};

/// Whether both are handles on one player.
#[cfg(not(test))]
pub fn same(a: &Player, b: &Player) -> bool {
    a.surface().key() == b.surface().key()
}

#[cfg(test)]
pub fn same(a: &Player, b: &Player) -> bool {
    a.is(b)
}

#[cfg(not(test))]
pub fn open(clip: Clip) -> Player {
    clip.player()
}

#[cfg(test)]
pub fn open(_: Clip) -> Player {
    Player::new()
}

/// `e` with the player's picture in it.
#[cfg(not(test))]
pub fn show(e: El, player: &Player, fit: SurfaceFit) -> El {
    e.video(player, fit)
}

/// `e` alone, which has the size its picture would.
#[cfg(test)]
pub fn show(e: El, _: &Player, _: SurfaceFit) -> El {
    e
}

#[cfg(test)]
mod stand_in {
    use std::sync::{Arc, Mutex, MutexGuard};

    use rune::{PlayerState, Waker};

    use ui_base::App;
    use ui_pictures::Rested;

    const LENGTH: f64 = 2.0;

    /// Loaded at once, two seconds long. Its time moves only by [`Player::run`].
    #[derive(Clone)]
    pub struct Player(Arc<Mutex<Tape>>);

    struct Tape {
        state: PlayerState,
        at: f64,
        /// GStreamer's pipeline, which plays on past the end until it is paused.
        turning: bool,
    }

    pub fn has_frame(_: &Player) -> bool {
        true
    }

    pub fn rest(app: &mut App, _: &Player, size: (u32, u32), then: impl FnOnce(&mut App, Option<Rested>)) {
        then(app, Some(Rested::blank(size)));
    }

    impl Player {
        pub fn is(&self, other: &Player) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }

        pub fn new() -> Self {
            Self(Arc::new(Mutex::new(Tape {
                state: PlayerState::Ready,
                at: 0.0,
                turning: false,
            })))
        }

        fn tape(&self) -> MutexGuard<'_, Tape> {
            self.0.lock().unwrap()
        }

        /// Lets `seconds` of it go by, if it plays.
        pub fn run(&self, seconds: f64) {
            let mut tape = self.tape();
            if tape.state != PlayerState::Playing {
                return;
            }
            tape.at = (tape.at + seconds).min(LENGTH);
            if tape.at >= LENGTH {
                tape.state = PlayerState::Ended;
            }
        }

        pub fn play(&self) {
            let mut tape = self.tape();
            if tape.state == PlayerState::Ended {
                tape.at = 0.0;
            }
            tape.state = PlayerState::Playing;
            tape.turning = true;
        }

        pub fn pause(&self) {
            let mut tape = self.tape();
            if tape.state == PlayerState::Playing {
                tape.state = PlayerState::Ready;
                tape.turning = false;
            }
        }

        pub fn seek(&self, to: f64) {
            let mut tape = self.tape();
            tape.at = to.clamp(0.0, LENGTH);
            tape.state = if tape.turning {
                PlayerState::Playing
            } else {
                PlayerState::Ready
            };
        }

        /// As a file it can't read any more leaves it.
        pub fn fail(&self) {
            self.tape().state = PlayerState::Failed("gone".into());
        }

        pub fn state(&self) -> PlayerState {
            self.tape().state.clone()
        }

        pub fn is_playing(&self) -> bool {
            self.state() == PlayerState::Playing
        }

        pub fn time(&self) -> f64 {
            self.tape().at
        }

        pub fn duration(&self) -> Option<f64> {
            Some(LENGTH)
        }

        pub fn natural_size(&self) -> Option<(u32, u32)> {
            Some((640, 360))
        }

        pub fn set_muted(&self, _: bool) {}

        pub fn set_waker(&self, _: Waker) {}
    }
}
