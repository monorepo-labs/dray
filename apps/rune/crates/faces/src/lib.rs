//! The marks that stand for someone, or for work going on: bot faces, a person's
//! picture, the thinking orb, and the switchers' dots.
//!
//! What moves does it on a clock the window drives ([`tick`]), without rebuilding a
//! view, and asks for no frame while it rests or is off screen. So drawing one does
//! keep something: where it is in its motion, told what it is doing now. Drawing the
//! same thing twice changes nothing.

mod avatar;
mod clock;
mod face;
mod generated;
mod grown;
mod marble;
mod motion;
mod orb;
mod paint;
mod person;
mod spinner;
mod track;

use rune::El;
use ui_theme::Theme;

pub use avatar::{Avatar, Colour, Shape};
pub use clock::{hide, now, reduce_motion, tick};
pub use face::{Face, Mood, Motion, face_of};
pub use generated::{COLOURS, SHAPES};
pub use marble::marble;
pub use orb::{Orb, OrbState};
pub use paint::{Finish, finish, set_finish, swatch};
pub use person::{avatar_url, person, person_lettered, person_photo, pictured};
pub use spinner::subtask_spinner;
pub use track::dot_track;

/// A bot's face, `size` points square. Two alike on one screen move as one, so a face
/// with an id behind it is better drawn with [`Face`].
#[track_caller]
pub fn bot_face(look: &Theme, avatar: &Avatar, size: f32, mood: Mood) -> El {
    let seed = format!("{}/{}", avatar.shape, avatar.colour.as_deref().unwrap_or_default());
    Face::new(seed, Some(avatar)).size(size).mood(mood).el(look)
}

/// A session's own mark, drawn from its id and never its title, which changes. Still:
/// a session is not a bot.
#[track_caller]
pub fn session_avatar(look: &Theme, session: &str) -> El {
    Face::new(session, None).still().el(look)
}

/// Work going on, beside words that say so. One on its own wants an [`Orb::label`].
pub fn orb(look: &Theme, size: f32) -> El {
    Orb::new(OrbState::Working).size(size).el(look)
}
