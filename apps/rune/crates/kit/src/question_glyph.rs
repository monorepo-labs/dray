use rune::{El, LineCap, Path, Shape, canvas};

use crate::Look;
use ui_theme::fade;

/// Blobatar's own triangle, 8 lower.
const FACE: &str = "M43.53 30.74Q49.7 20.53 55.69 30.84L76.05 65.89Q82.04 76.2 69.88 76.1L28.56 75.76Q16.4 75.66 22.57 65.45L43.53 30.74Z";
/// Lucide's question mark, at 1.6 times its size.
const MARK: &str = "M44.844 51.2a4.8 4.8 0 0 1 9.328 1.6c0 3.2 -4.8 4.8 -4.8 4.8M49.5 64h.016";

/// An open question's face in the "Waiting on you" card (`QuestionGlyph.tsx`),
/// which sits in an avatar's slot at an avatar's weight.
pub fn question_glyph(look: &Look, size: f32) -> El {
    let shape = Shape::new()
        .fill_path(&Path::from_svg(FACE), fade(look.c.foreground, 0.8))
        // A stroke is in points, whatever the view box.
        .stroke_path(
            &Path::from_svg(MARK),
            4.4 * size / 100.0,
            LineCap::Round,
            look.c.background,
        )
        .view_box(100.0, 100.0);
    canvas(shape).size(size, size).a11y_hidden()
}
