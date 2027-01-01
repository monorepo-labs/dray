//! The player behind a recording, and in tests one that decodes nothing.
//! Rune gives a headless decode a fixed number of seconds, then fails the clip for
//! good, so on a busy machine a test over a real file lost its player.

#[cfg(test)]
pub use stand_in::{Player, opened};
#[cfg(not(test))]
pub use ui_pictures::Player;

use rune::{El, SurfaceFit};
#[cfg(test)]
pub use stand_in::{NEEDS_FRAME, another, bring, came_to_nothing, has_frame, open, open_sound, rest, run_on};
#[cfg(not(test))]
use ui_pictures::Clip;
#[cfg(not(test))]
pub use ui_pictures::{NEEDS_FRAME, another, bring, came_to_nothing, has_frame, rest, run_on};

/// A player of the picture in `clip`.
#[cfg(not(test))]
pub fn open(clip: Clip) -> Player {
    clip.player()
}

/// A player of the sound of a file that has no picture.
#[cfg(not(test))]
pub fn open_sound(clip: Clip) -> Player {
    clip.sound()
}

/// `e` with the player's picture in it.
#[cfg(not(test))]
pub fn show(e: El, player: &Player, fit: SurfaceFit) -> El {
    player.show(e, fit)
}

/// `e` alone, which has the size its picture would.
#[cfg(test)]
pub fn show(e: El, _: &Player, _: SurfaceFit) -> El {
    e
}

#[cfg(test)]
mod stand_in {
    use std::cell::Cell;
    use std::sync::{Arc, Mutex, MutexGuard, Weak};

    use rune::{MediaSource, PlayerState, Waker};

    use ui_base::App;
    use ui_pictures::{Clip, Rest, Rested};

    const LENGTH: f64 = 2.0;
    const SIZE: (u32, u32) = (640, 360);
    pub const NEEDS_FRAME: bool = true;

    thread_local!(static OPENED: Cell<usize> = const { Cell::new(0) });

    /// How many players this test has opened.
    pub fn opened() -> usize {
        OPENED.get()
    }

    /// Loaded at once, two seconds long. Its time moves only by [`Player::run`].
    #[derive(Clone)]
    pub struct Player(Arc<Mutex<Tape>>);

    struct Tape {
        state: PlayerState,
        at: f64,
        /// GStreamer's pipeline, which plays on past the end until it is paused.
        turning: bool,
        framed: bool,
        /// Whether its file has a picture this machine can play.
        pictured: bool,
        /// It is a player of sound.
        heard: bool,
    }

    /// One of a video, which finds no picture in a file named `sound…` or `unknown…`.
    pub fn open(clip: Clip) -> Player {
        let player = Player::new();
        if let Clip::Source(MediaSource::File(path)) = clip {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let pictured = !name.starts_with("sound") && !name.starts_with("unknown");
            let mut tape = player.tape();
            (tape.pictured, tape.framed) = (pictured, pictured);
        }
        player
    }

    /// One of a sound, which needs no picture.
    pub fn open_sound(clip: Clip) -> Player {
        let player = open(clip);
        player.tape().heard = true;
        player
    }

    /// Whether it found no picture and is no player of sound.
    pub fn came_to_nothing(player: &Player) -> bool {
        let tape = player.tape();
        !tape.pictured && !tape.heard
    }

    /// One of its sound, for a file named `sound…` alone.
    pub fn another(app: &mut App, path: &str, _: &Player, then: impl FnOnce(&mut App, Option<Player>)) {
        let player = path.contains("/sound").then(|| open_sound(Clip::Source(path.into())));
        then(app, player);
    }

    pub fn has_frame(player: &Player) -> bool {
        player.tape().framed
    }

    /// [`Player::frame`] brings it.
    pub fn bring(_: &App, _: &Player, _: Weak<()>, _: impl FnOnce(&mut App)) {}

    /// [`Player::run`] ends it.
    pub fn run_on(_: &Player) {}

    pub fn rest(
        app: &mut App,
        _: &Player,
        size: impl FnOnce((u32, u32)) -> (u32, u32),
        then: impl FnOnce(&mut App, Option<Rest>),
    ) {
        let still = Rested::blank(size(SIZE));
        let (natural, length) = (SIZE, Some(LENGTH));
        then(app, Some(Rest { still, natural, length }));
    }

    impl Player {
        pub fn is(&self, other: &Player) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }

        pub fn new() -> Self {
            OPENED.set(OPENED.get() + 1);
            Self(Arc::new(Mutex::new(Tape {
                state: PlayerState::Ready,
                at: 0.0,
                turning: false,
                framed: true,
                pictured: true,
                heard: false,
            })))
        }

        /// Never: it stands in for the system's.
        pub fn is_own(&self) -> bool {
            false
        }

        /// Whether it was opened as a player of sound.
        pub fn is_audio(&self) -> bool {
            self.tape().heard
        }

        fn tape(&self) -> MutexGuard<'_, Tape> {
            self.0.lock().unwrap()
        }

        /// Takes its frame away, as before the first one is in, or brings it.
        pub fn frame(&self, framed: bool) {
            self.tape().framed = framed;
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
            self.tape().pictured.then_some(SIZE)
        }

        pub fn set_muted(&self, _: bool) {}

        pub fn set_waker(&self, _: Waker) {}
    }
}
