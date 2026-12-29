use rune::{Beat, Color, El, LoopSpec, Sequence, Shape, ShapeGradient, col, el, row, text};
use ui_base::faces::{Avatar, Face, Mood, Motion};
use ui_base::kit::Look;
use ui_base::{App, Place, radius, type_};

const HEIGHT: f32 = 128.0;

fn face(size: f32) -> Face {
    let avatar = Avatar {
        shape: "round".into(),
        hue: 250.0,
        colour: Some("blue".into()),
    };
    Face::new("labs", Some(&avatar)).size(size)
}

/// `--animate-talk`.
static TALK: [Beat; 9] = [
    Beat::new(0.0).scale(1.02),
    Beat::new(0.192).scale(1.1),
    Beat::new(0.384).scale(1.04),
    Beat::new(0.608).scale(1.12),
    Beat::new(0.832).scale(1.03),
    Beat::new(1.024).scale(1.08),
    Beat::new(1.28).scale(1.02),
    Beat::new(1.44).scale(1.09),
    Beat::new(1.6).scale(1.02),
];

/// The Feed's own posts on its own ground, a little smaller, running off the
/// right and the bottom.
pub fn feed(app: &App) -> El {
    let posts = app.draw(Place::FeedSample);
    let posts = posts.map(|e| e.absolute(0.0, 14.0).scale(0.7).origin(0.0, 0.0));
    el().w_full()
        .h_full()
        .radius(radius::LG)
        .clip_rounded(radius::LG)
        .fill(app.look().sheet())
        .children(posts)
}

/// The bot's face as it moves while its reply is read out.
pub fn voice(look: &Look) -> El {
    let face = el()
        .key("labs/talk")
        .child(face(64.0).mood(Mood::Alive(0.8)).motion(Motion::Full).el(look))
        .looping(LoopSpec::sequence(Sequence::new(&TALK).repeating()));
    row()
        .w_full()
        .h(HEIGHT)
        .center()
        .radius(radius::LG)
        .fill(Color::BLACK)
        .child(face)
}

/// A screen, menu bar and all, with a bot's replies stacked beside its face up
/// in the corner.
pub fn bubbles(look: &Look, mac: bool) -> El {
    let bar = |w: f32| el().size(w, 4.0).radius(2.0).fill(Color::WHITE.alpha(0.7));
    // Apple's mark is a private-use glyph, a box in any font but Apple's.
    let apple = mac.then(|| {
        let font = rune::TextStyle {
            size: 8.0,
            line_height: 8.0,
            ..type_::TINY
        };
        text("\u{f8ff}").font(font).color(Color::WHITE)
    });
    let menu_bar = row()
        .w_full()
        .h(12.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .fill(Color::WHITE.alpha(0.25))
        .children(apple)
        .children([12.0, 8.0, 8.0, 12.0].map(bar))
        .child(el().grow(1.0))
        .child(bar(20.0));
    let words = |share: f32| el().w_frac(share).h(4.0).radius(2.0).fill(Color::WHITE.alpha(0.8));
    let bubble = |share: f32| {
        col()
            .w_frac(share)
            .gap(4.0)
            .px(10.0)
            .py(8.0)
            .radius(radius::XL)
            .fill(Color::srgb(0x0a84ff))
            .child(words(1.0))
            .child(words(2.0 / 3.0))
    };
    let replies = row()
        .pin(None, Some(28.0), Some(12.0), None)
        .w_frac(0.6)
        .gap(6.0)
        .items_start()
        .child(face(24.0).el(look))
        .child(col().grow(1.0).min_w(0.0).gap(4.0).children([1.0, 0.75].map(bubble)));
    let sky = [
        (0.0, Color::srgb(0xf59e0b)),
        (0.35, Color::srgb(0xdb2777)),
        (0.7, Color::srgb(0x4c1d95)),
        (1.0, Color::srgb(0x1e1b4b)),
    ];
    col()
        .w_full()
        .h(HEIGHT)
        .radius(radius::LG)
        .clip_rounded(radius::LG)
        .shape_with(move |[w, h], _| {
            // `120% 90% at 20% 110%`, of a box as wide as its card.
            let sky = ShapeGradient::radial([0.2 * w, 1.1 * h], [1.2 * w, 0.9 * h], sky);
            Shape::new().rect_gradient([0.0, 0.0, w, h], sky)
        })
        .child(menu_bar)
        .child(replies)
}
