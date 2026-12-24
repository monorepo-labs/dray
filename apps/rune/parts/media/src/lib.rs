//! Images, attachments, videos and recordings, wherever they show.
//!
//! A stand-in. PARTS.md, "media", says what goes here.

use ui_base::Part;

pub struct Media;

impl Part for Media {
    fn id(&self) -> &'static str {
        "media"
    }
}
