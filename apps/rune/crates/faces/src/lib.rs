//! The marks that stand for someone, or for work going on: bot faces, a
//! person's initial, the orb.
//!
//! Drawn still and flat for now. The gradient finish, breathing, the typing
//! dots, eyes that follow the pointer, and the orb's own motion are the `faces`
//! part's to finish (PARTS.md); the signatures here are what others call.

mod generated;
mod marble;

use rune::{Color, El, LineCap, LoopSpec, Path, Shape as Drawing, canvas, el, oklch, row, text};
use ui_theme::{Theme, fade, type_};

pub use generated::{COLOURS, SHAPES};
pub use marble::marble;

/// A body in a 100-unit box, and its eyes: width, height, the space between, and how far down they sit.
pub struct Shape {
    pub name: &'static str,
    pub eyes: [f32; 4],
    pub path: &'static str,
}

pub struct Colour {
    pub name: &'static str,
    pub label: &'static str,
    pub hue: f32,
    pub fill: u32,
}

/// What a bot saved as its face.
#[derive(Clone, Debug, PartialEq)]
pub struct Avatar {
    pub shape: String,
    pub hue: f32,
    pub colour: Option<String>,
}

/// What a face is doing. Drives its motion.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mood {
    #[default]
    Idle,
    /// Awake, `0.0` calm to `1.0` lively.
    Alive(f32),
    Working,
}

/// Colours a bare hue stands for: the eight a face could be before they had names.
const BY_HUE: [&str; 8] = ["red", "orange", "amber", "green", "teal", "blue", "purple", "pink"];

impl Avatar {
    /// The face of something with no pick of its own. The same on every client.
    pub fn seeded(seed: &str) -> Avatar {
        // `charCodeAt(0)` of each character: past the basic plane, its first half alone.
        let unit = |c: char| c.encode_utf16(&mut [0; 2])[0] as u32;
        let mut hash = seed.chars().fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(unit(c)));
        hash = (hash ^ (hash >> 16)).wrapping_mul(0x45d_9f3b);
        hash ^= hash >> 16;
        let colour = &COLOURS[(hash >> 8) as usize % COLOURS.len()];
        let shape = SHAPES[hash as usize % SHAPES.len()].name;
        Avatar {
            shape: shape.into(),
            hue: colour.hue,
            colour: Some(colour.name.into()),
        }
    }

    fn shape(&self) -> &'static Shape {
        let name = match self.shape.as_str() {
            "sun" => "nub",
            name => name,
        };
        SHAPES.iter().find(|s| s.name == name).unwrap_or(&SHAPES[0])
    }

    fn fill(&self) -> Color {
        let named = self
            .colour
            .as_deref()
            .and_then(|name| COLOURS.iter().find(|c| c.name == name));
        let by_hue = || COLOURS.iter().find(|c| BY_HUE.contains(&c.name) && c.hue == self.hue);
        named
            .or_else(by_hue)
            .map_or_else(|| oklch(0.68, 0.15, self.hue), |c| Color::srgb(c.fill))
    }
}

/// A bot's face, `size` points square.
pub fn bot_face(look: &Theme, avatar: &Avatar, size: f32, _mood: Mood) -> El {
    let shape = avatar.shape();
    let [w, h, gap, centre] = shape.eyes;
    let dark_eyes = look.dark || matches!(avatar.colour.as_deref(), Some("white" | "yellow"));
    let ink = if dark_eyes { Color::srgb(0x1d2440) } else { Color::WHITE };
    let eye = |x: f32| ([x, centre - h / 2.0, w, h], w / 2.0);
    let (left, r) = eye(50.0 - gap / 2.0 - w);
    let (right, _) = eye(50.0 + gap / 2.0);
    let drawing = Drawing::new()
        .fill_svg(shape.path, avatar.fill())
        .rounded_rect(left, r, ink)
        .rounded_rect(right, r, ink)
        .view_box(100.0, 100.0);
    canvas(drawing).size(size, size)
}

/// A person: their initial on a quiet disc. The picture over it is the `faces` part's.
pub fn person(look: &Theme, name: &str, size: f32) -> El {
    let initial = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let style = rune::TextStyle {
        size: size * 0.55,
        line_height: size,
        ..type_::medium(type_::TINY)
    };
    row()
        .size(size, size)
        .center()
        .radius(size / 2.0)
        .fill(look.c.muted)
        .child(text(initial).font(style).color(look.c.muted_foreground))
}

/// Work going on. A turning ring stands in for the thinking orb until it is ported.
pub fn orb(look: &Theme, size: f32) -> El {
    let r = size * 0.32;
    let arc = |from: f32, to: f32, ink| {
        let path = Path::arc(
            [size / 2.0; 2],
            r,
            from * std::f32::consts::TAU,
            to * std::f32::consts::TAU,
        );
        Drawing::new()
            .stroke_path(&path, 1.5, LineCap::Round, ink)
            .view_box(size, size)
    };
    let c = look.c.foreground;
    el().size(size, size)
        .role("status")
        .label("Working")
        .child(canvas(arc(0.0, 1.0, fade(c, 0.18))).absolute(0.0, 0.0).size(size, size))
        .child(
            canvas(arc(0.0, 0.3, c))
                .absolute(0.0, 0.0)
                .size(size, size)
                .looping(LoopSpec::rotation(1.6)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The React app's `seededAvatar`, run over the same seeds.
    #[test]
    fn a_seed_draws_the_face_every_other_client_draws() {
        let face = |seed| {
            let a = Avatar::seeded(seed);
            (a.shape, a.colour.unwrap_or_default())
        };
        for (seed, shape, colour) in SEEDS {
            assert_eq!(face(seed), (shape.to_string(), colour.to_string()), "{seed}");
        }
    }

    const SEEDS: [(&str, &str, &str); 4] = [
        ("a", "cloud", "red"),
        ("developer", "nub", "grey"),
        ("01a2a68c-c95f-73a2-beb9-582b1f2e09cf", "ghost", "pink"),
        ("Ünïcode 🙂", "clover", "blue"),
    ];
}
