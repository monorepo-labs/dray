//! What the brand's full-window pages share: the sign-in gate, onboarding and
//! What's New (`GateHeading`, `GateCards` and `GateTiles` in `SignInGate.tsx`).
//! They are black in every theme, so their colours are React's own literals.

use rune::{Color, El, Shape, TextStyle, canvas, el, row, text};

/// Below this window width the words lose their indent (Tailwind's `lg`).
const LG: f32 = 1024.0;

/// How far the words over the cards stand in from them, in a window this wide.
pub fn brand_indent(window: f32) -> f32 {
    if window < LG { 0.0 } else { 102.0 }
}

/// The page's one big line.
pub fn brand_heading(words: impl Into<String>, window: f32) -> El {
    const HEADING: TextStyle = TextStyle::new(36.0, 300.0).lh(40.0).tracking(-0.03 * 36.0);
    row().w_full().pt(14.0).pb(40.0).pl(brand_indent(window)).child(
        text(words.into())
            .font(HEADING)
            .color(Color::WHITE)
            .role("heading")
            .wrap()
            .shrink(),
    )
}

/// A row of cards that share its width.
pub fn brand_cards(cards: impl IntoIterator<Item = El>) -> El {
    row().w_full().gap(2.0).children(cards)
}

const STRIP: (f32, f32) = (1440.0, 300.0);
const TILE: f32 = 60.0;

/// `[x, y]` of each tile on the strip, by its fill: the picked frame's own.
#[rustfmt::skip]
const TILES: [(u32, &[[u16; 2]]); 4] = [
    (0x121212, &[
        [0, 180], [60, 60], [180, 240], [300, 180], [420, 240], [480, 180], [660, 180], [720, 120], [960, 120], [1020, 180],
        [1020, 240], [1080, 240], [1140, 120], [1140, 240], [1200, 240], [1260, 120],
    ]),
    (0x0c0c0c, &[
        [0, 240], [120, 240], [180, 120], [180, 180], [240, 180], [300, 120], [420, 180], [540, 180], [540, 240], [660, 120],
        [660, 240], [720, 240], [780, 240], [840, 120], [900, 120], [960, 180], [1260, 240], [1380, 240],
    ]),
    (0x181818, &[
        [60, 180], [60, 240], [240, 240], [300, 240], [360, 60], [360, 240], [600, 180], [600, 240], [840, 180], [840, 240],
        [900, 240], [1140, 180], [1260, 60], [1320, 240],
    ]),
    (0x1f1f1f, &[[480, 240], [960, 240], [1260, 180]]),
];

/// The black-on-black tiles along the bottom, each striped like the site's.
/// `window` is what the strip is centred in, and may be narrower than it.
pub fn brand_tiles(window: (f32, f32)) -> El {
    let strip = rune::memo("brand/tiles", 0, || {
        let mut shape = Shape::new();
        for (fill, tiles) in TILES {
            // `#00000080` over the fill, mixed here so no two rectangles overlap.
            let channel = ((fill & 0xff) as f32 * (1.0 - 128.0 / 255.0)).round() as u32;
            let (fill, stripe) = (Color::srgb(fill), Color::srgb(channel * 0x010101));
            for [x, y] in tiles.iter().map(|at| at.map(f32::from)) {
                for bar in (0..TILE as u16).step_by(6).map(|bar| x + f32::from(bar)) {
                    shape = shape
                        .rect([bar, y, 2.0, TILE], stripe)
                        .rect([bar + 2.0, y, 4.0, TILE], fill);
                }
            }
        }
        canvas(shape).size(STRIP.0, STRIP.1)
    });
    el().absolute((window.0 - STRIP.0) / 2.0, window.1 - STRIP.1)
        .size(STRIP.0, STRIP.1)
        .inert()
        .child(strip)
}
