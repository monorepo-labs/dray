//! Pictures in chats: reading them, remembering them within one budget, and the
//! rows that show them.
//!
//! A chat wraps its scroller in [`watch_scroller`] and hands each row a [`Root`];
//! the rows are [`image_row`], [`media_row`], [`gallery`] and [`proof_image`].
//! A row kept behind `rune::memo` puts [`version`] in its version. Clicking a
//! picture opens [`Viewer`], which [`PictureViewer`] hosts and `parts/media` draws.
//!
//! The React files say why each rule is there; [`cache`] has the budget,
//! [`load`] the reading, [`near`] what counts as near.

mod cache;
mod clip;
mod load;
mod media_path;
mod near;
mod player;
mod rested;
mod rows;
mod size;
mod sound;
mod source;
mod thumbnail;
mod viewer;

pub use cache::{BUDGET_BYTES, KEPT_FOR_MS, viewed_around};
pub use clip::{Clip, clip, clip_of_own};
pub use load::{Drawn, Layers, Pictures, carry, lend, shown, supply, version};
pub use media_path::{is_recording, is_screenshot};
pub use near::{NEAR_SCREENS, Root, on_placed, watch_scroller};
pub use player::{Player, UNPLAYABLE};
pub use rested::{NEEDS_FRAME, Rest, Rested, bring, has_frame, rest, run_on};
pub use rows::{Side, ask, cover, gallery, gallery_picture, image_row, media_row, placed, proof_image, thumb, watch};
pub use size::{Room, Size, header_size};
pub use sound::{another, came_to_nothing};
pub use source::{Media, Picture};
pub use thumbnail::small_thumb;
pub use ui_text::borrowed::{MediaKind, media_kind};
pub use viewer::{MediaSet, PictureViewer, Viewer, keep};
