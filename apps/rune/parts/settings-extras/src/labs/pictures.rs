use rune::{Beat, Color, El, LoopSpec, Sequence, Shape, ShapeGradient, col, el, icon, row, text};
use ui_base::faces::{Avatar, Face, Mood, Motion};
use ui_base::kit::Look;
use ui_base::{fade, icons::dray, radius, type_};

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

/// Two posts of the Feed: one with its answers, one with its heart.
pub fn feed(look: &Look) -> El {
    let c = &look.c;
    let line = |w: f32| el().size(w, 5.0).radius(2.5).fill(fade(c.foreground, 0.22));
    let pill = |w: f32, fill: Color| el().size(w, 14.0).radius(7.0).fill(fill);
    let post = |hue: f32, colour: &str, name: f32, words: [f32; 2], below: El| {
        let avatar = Avatar {
            shape: "round".into(),
            hue,
            colour: Some(colour.into()),
        };
        let name = el().size(name, 6.0).radius(3.0).fill(fade(c.foreground, 0.7));
        let said = col()
            .gap(6.0)
            .pt(4.0)
            .child(name)
            .children(words.map(line))
            .child(below);
        row()
            .gap(10.0)
            .items_start()
            .child(Face::new(colour, Some(&avatar)).size(28.0).still().el(look))
            .child(said)
    };
    let answers = [pill(44.0, c.primary), pill(36.0, fade(c.foreground, 0.12))];
    let answers = row().pt(3.0).gap(6.0).children(answers);
    let heart = row()
        .pt(1.0)
        .child(icon(&dray::HEART, 14.0).color(Color::srgb(0xef4444)));
    let posts = [
        post(40.0, "orange", 52.0, [212.0, 148.0], answers),
        post(250.0, "blue", 40.0, [186.0, 122.0], heart),
    ];
    // Side by side, or one over the other would not fit the picture.
    row()
        .w_full()
        .h(HEIGHT)
        .center()
        .gap(40.0)
        .radius(radius::LG)
        .clip_rounded(radius::LG)
        .fill(c.background)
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
