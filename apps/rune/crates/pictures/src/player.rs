//! What plays a video: the system's own player, and Dray's for what that can't.

use std::sync::Arc;
use std::time::Instant;

use rune::live::Wake;
use rune::native_surface::{Clock, NativeSurface};
use rune::{El, MediaSource, PlayerState, SurfaceFit, Waker};

/// What a file that no player here takes says in its place.
pub const UNPLAYABLE: &str = "This video's format can't be played here.";

/// A video's player, or a sound's. Its clones are one player.
#[derive(Clone)]
pub enum Player {
    System(rune::Player),
    /// Dray's, which is slower and holds its frames in memory.
    Own(ui_decoder::Player),
}

macro_rules! either {
    ($of:expr, $player:ident => $does:expr) => {
        match $of {
            Player::System($player) => $does,
            Player::Own($player) => $does,
        }
    };
}

impl Player {
    /// Whether it is Dray's.
    pub fn is_own(&self) -> bool {
        matches!(self, Player::Own(_))
    }

    /// Whether both are handles on one player.
    pub fn is(&self, other: &Player) -> bool {
        self.surface().key() == other.surface().key()
    }

    /// `e` with its picture in it.
    pub fn show(&self, e: El, fit: SurfaceFit) -> El {
        match self {
            Player::System(player) => e.video(player, fit),
            Player::Own(player) => player.show(e, fit),
        }
    }

    /// What its picture is drawn on.
    pub(crate) fn surface(&self) -> &NativeSurface {
        either!(self, p => p.surface())
    }

    /// The file it was opened on.
    pub(crate) fn source(&self) -> &MediaSource {
        either!(self, p => p.source())
    }

    /// Has it look at the time, as being drawn does.
    pub(crate) fn nudge(&self, wake: &Arc<Wake>) {
        self.surface().pull_video(Clock::Display(Instant::now()), wake, None);
    }

    /// Plays on, or from the beginning once it has ended.
    pub fn play(&self) {
        either!(self, p => p.play());
    }

    /// Stops where it is, its sound too.
    pub fn pause(&self) {
        either!(self, p => p.pause());
    }

    /// To the frame at `to` seconds.
    pub fn seek(&self, to: f64) {
        either!(self, p => p.seek(to));
    }

    /// To the key frame near `to`, which is there sooner.
    pub fn seek_fast(&self, to: f64) {
        either!(self, p => p.seek_fast(to));
    }

    /// Where it is in its life. A failed one says why.
    pub fn state(&self) -> PlayerState {
        either!(self, p => p.state())
    }

    /// Whether it was told to play and has not ended.
    pub fn is_playing(&self) -> bool {
        either!(self, p => p.is_playing())
    }

    /// Whether it is on its way to where it was last sent.
    pub fn is_seeking(&self) -> bool {
        either!(self, p => p.is_seeking())
    }

    /// Seconds in.
    pub fn time(&self) -> f64 {
        either!(self, p => p.time())
    }

    /// Its length in seconds, or none while that is not known.
    pub fn duration(&self) -> Option<f64> {
        either!(self, p => p.duration())
    }

    /// Its picture's size upright, or none while there is none.
    pub fn natural_size(&self) -> Option<(u32, u32)> {
        either!(self, p => p.natural_size())
    }

    /// Whether it plays a sound alone.
    pub fn is_audio(&self) -> bool {
        either!(self, p => p.is_audio())
    }

    /// Whether its sound is off.
    pub fn muted(&self) -> bool {
        either!(self, p => p.muted())
    }

    /// Turns its sound off, or on again. Its time goes on either way.
    pub fn set_muted(&self, muted: bool) {
        either!(self, p => p.set_muted(muted));
    }

    /// Called, from any thread, as its state changes.
    pub fn set_waker(&self, waker: Waker) {
        either!(self, p => p.set_waker(waker));
    }
}
