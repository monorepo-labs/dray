//! The four pictures, the React app's own files, read where they are.

use std::sync::{Arc, OnceLock};

use crate::stage::{Picture, sheet};

#[derive(Clone, Copy, Debug)]
pub enum Art {
    /// The scene in parts, for the shader.
    Atlas,
    /// The scene as one, for a page that holds still.
    Winter,
}

/// The sheet for the shader, and the size of the picture it was made of.
pub struct Sheet {
    pub of: (usize, usize),
    pub size: (usize, usize),
    pub rgba: Arc<[u8]>,
}

/// The sheet for a mode, worked out once a run. As slow as [`load`] the first time.
pub fn atlas(night: bool) -> Option<&'static Sheet> {
    static MADE: [OnceLock<Option<Sheet>>; 2] = [const { OnceLock::new() }; 2];
    let make = || {
        let got = load(Art::Atlas, night)?;
        let all = sheet(&got);
        Some(Sheet {
            of: (got.w, got.h),
            size: (all.w, all.h),
            rgba: all.rgba.into(),
        })
    };
    MADE[usize::from(night)].get_or_init(make).as_ref()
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
