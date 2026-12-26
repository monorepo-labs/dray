use rune::{Color, El, Shape, TextStyle, col, el, row, text};
use ui_base::theme::Theme;
use ui_base::{App, radius, type_};

use crate::{Card, Reel, play, playing};

/// The card's ink: its text and its drawing.
pub fn ink(look: &Theme) -> Color {
    or(look.var("--break-ink"), look.c.foreground)
}

fn or(set: Color, rest: Color) -> Color {
    if set.a > 0.0 { set } else { rest }
}

/// A card's body in the site's language: each palette's loudest colour, with
/// 2px stripes every 6px, the site's own pitch.
pub fn face(look: &Theme, corner: f32) -> El {
    let stripe = or(
        look.var("--break-stripe"),
        Color::BLACK.alpha(f32::from(0x12_u8) / 255.0),
    );
    let stripes = el()
        .key("stripes")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .clip_rounded(corner)
        .shape_with(move |[w, h], _| {
            let ends = (0..).map(|i| i as f32 * 6.0).take_while(|x| *x < w);
            ends.fold(Shape::new(), |s, x| s.rect([x, 0.0, 2.0_f32.min(w - x), h], stripe))
        });
    col()
        .radius(corner)
        .fill(or(look.var("--break-card"), look.var("--surface-card")))
        .child(stripes)
}

/// A card's line in `width` points, broken so its lines are near one length
/// (`text-balance`).
pub fn title(line: &str, style: TextStyle, width: f32, ink: Color) -> El {
    let height = |w: f32| rune::text::measure(line, &[], style, Some(w)).1;
    let whole = height(width);
    let (mut narrow, mut fits) = (0.0, width);
    while fits - narrow > 0.5 {
        let mid = (narrow + fits) / 2.0;
        // A word wider than the line would hang out of it, at no cost in lines.
        let holds = rune::text::measure(line, &[], style, Some(mid)).0 <= mid;
        if holds && height(mid) <= whole {
            fits = mid;
        } else {
            narrow = mid;
        }
    }
    row()
        .w(width)
        .child(text(line).font(style).color(ink).wrap().w(fits.ceil().min(width)))
}

/// A card shrunk for Settings' picker, `width` points across: flat, its
/// drawing held still until the pointer is over it.
pub fn tile(app: &App, card: &'static Card, width: f32) -> El {
    let look = app.look();
    let ink = ink(look);
    let drawing = match playing(app, card.name) {
        Some(reel) => reel.draw(ink),
        None => Reel::still(card.scene, ink),
    };
    let style = TextStyle::new(13.0, 400.0)
        .lh(type_::line(13.0 * 1.2))
        .tracking(13.0 * -0.02);
    let ring = rune::Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        color: Color::BLACK.alpha(f32::from(0x0F_u8) / 255.0),
        inset: false,
    };
    face(look, radius::LG)
        .key(format!("break-tile/{}", card.name))
        .w(width)
        .h_full()
        .box_shadow(ring)
        .on_hover_change(move |app: &mut App, on, _| play(app, card, on))
        .child(
            row()
                .h(80.0)
                .pt(8.0)
                .items_end()
                .justify_center()
                .child(drawing.size(72.0 * 160.0 / 110.0, 72.0)),
        )
        .child(
            el().px(12.0)
                .pt(8.0)
                .pb(12.0)
                .child(title(card.text, style, width - 24.0, ink)),
        )
}
