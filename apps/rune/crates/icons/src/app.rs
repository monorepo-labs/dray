use rune::{El, icon};

use crate::{Ink, art, lucide};

/// An installed app's own icon, a `data:` URL, or a window where it keeps none
/// (`AppIcon.tsx`). Unnamed: the app's name is always beside it or in a tooltip.
pub fn app_icon(picture: Option<&str>, size: f32, ink: impl Into<Ink>) -> El {
    let Some(url) = picture.filter(|url| !url.is_empty()) else {
        return ink
            .into()
            .on(icon(&lucide::APP_WINDOW, size))
            .shrink_by(0.0)
            .a11y_hidden();
    };
    match art(url) {
        Some(art) => art.stretched(size),
        None => rune::el().size(size, size).shrink_by(0.0),
    }
    .a11y_hidden()
}
