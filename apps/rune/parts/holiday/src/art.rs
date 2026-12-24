//! The four pictures, the React app's own files, read where they are.

use std::sync::Arc;

use crate::stage::Picture;

#[derive(Clone, Copy, Debug)]
pub enum Art {
    /// The scene in parts, for the shader.
    Atlas,
    /// The scene as one, for a page that holds still.
    Winter,
}

/// Decodes a picture, or `None` where it cannot be. It takes a while: never on
/// the window's own thread.
pub fn load(art: Art, night: bool) -> Option<Picture> {
    const DARK: [&[u8]; 2] = [
        include_bytes!("../../../../desktop/src/components/holiday/atlas-dark.webp"),
        include_bytes!("../../../../desktop/src/components/holiday/winter-dark.webp"),
    ];
    const LIGHT: [&[u8]; 2] = [
        include_bytes!("../../../../desktop/src/components/holiday/atlas-light.webp"),
        include_bytes!("../../../../desktop/src/components/holiday/winter-light.webp"),
    ];
    let bytes = if night { DARK } else { LIGHT }[art as usize];
    let read = rune::decode_rgba_scaled(Arc::<[u8]>::from(bytes), 8192, rune::ImageLimits::default());
    match futures::executor::block_on(read) {
        Ok((w, h, rgba)) => Some(Picture {
            w: w as usize,
            h: h as usize,
            rgba,
        }),
        Err(e) => {
            log::warn!("holiday: {art:?} would not open: {e}");
            None
        }
    }
}
