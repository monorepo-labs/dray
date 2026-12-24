use rune::{Color, El, TextStyle, el, icon, row, text};
use ui_theme::Theme;

use crate::{Ink, art, cut, dray};

/// A sandbox provider's mark, wherever a machine on it is named
/// (`SandboxIcon.tsx`). A plugin's is `picture`, from its marketplace listing,
/// else the first letter of `name` on the tile the others use.
pub fn sandbox_icon(
    look: &Theme,
    provider: &str,
    name: &str,
    picture: Option<&str>,
    size: f32,
    ink: impl Into<Ink>,
) -> El {
    let (ink, line) = (ink.into(), look.c.card);
    match provider {
        "boat" => ink.on(icon(&dray::BOAT, size)).shrink_by(0.0),
        "instabox" => cut(&dray::CUBE, &dray::CUBE_CUT, size, ink, line),
        "agent37" => cut(&dray::TERMINAL, &dray::TERMINAL_CUT, size, ink, line),
        "e2b" => cut(&dray::BRACKETS, &dray::BRACKETS_CUT, size, ink, line),
        _ => match picture.filter(|url| !url.is_empty()) {
            Some(url) => art(url).map_or_else(|| el().size(size, size).shrink_by(0.0), |art| art.el(size)),
            None => letter(name, size, ink, line),
        },
    }
    .a11y_hidden()
}

/// An 18 by 18 tile in a 24 box, its letter 14 high and standing on 17.
fn letter(name: &str, size: f32, ink: Ink, line: Color) -> El {
    let unit = size / 24.0;
    let first: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    let font = TextStyle {
        // Inter centred in a line of the whole box stands on 17.1 of its 24.
        line_height: size,
        ..TextStyle::new(14.0 * unit, 700.0)
    };
    let tile = el()
        .absolute(3.0 * unit, 3.0 * unit)
        .size(18.0 * unit, 18.0 * unit)
        .radius(5.0 * unit);
    el().size(size, size).shrink_by(0.0).child(ink.fill(tile, 1.0)).child(
        row()
            .absolute(0.0, 0.0)
            .size(size, size)
            .center()
            .child(text(first).font(font).color(line)),
    )
}
