//! What a bot saved as its face, as the picker reads and writes it
//! (`lib/botAvatar.ts`). Drawing one is `ui_faces`'s.

use rune::{Color, El};
use ui_base::dray_core::bots::BotAvatar;
use ui_base::faces::{Avatar, COLOURS, Colour, SHAPES};
use ui_base::mix;

/// The face a new bot starts on, and one made before there was a pick.
pub fn default_avatar() -> BotAvatar {
    BotAvatar {
        shape: "round".into(),
        hue: 250.0,
        colour: Some("white".into()),
    }
}

pub fn drawn(avatar: &BotAvatar) -> Avatar {
    Avatar {
        shape: avatar.shape.clone(),
        hue: avatar.hue as f32,
        colour: avatar.colour.clone(),
    }
}

/// The shape a face is drawn as: its own, its heir's if retired, or round for
/// a name this build cannot draw.
pub fn shape_of(avatar: &BotAvatar) -> &'static str {
    let name = match avatar.shape.as_str() {
        "sun" => "nub",
        name => name,
    };
    SHAPES.iter().find(|s| s.name == name).map_or("round", |s| s.name)
}

/// Its palette colour: by name, or by the hue alone for a face saved before
/// colours had names, when there were these eight.
pub fn colour_of(avatar: &BotAvatar) -> Option<&'static Colour> {
    const BY_HUE: [&str; 8] = ["red", "orange", "amber", "green", "teal", "blue", "purple", "pink"];
    let named = avatar.colour.as_deref();
    let named = named.and_then(|name| COLOURS.iter().find(|c| c.name == name));
    named.or_else(|| {
        COLOURS
            .iter()
            .find(|c| BY_HUE.contains(&c.name) && f64::from(c.hue) == avatar.hue)
    })
}

/// What picking `colour` writes: its name, and its hue for older builds.
pub fn with_colour(avatar: &BotAvatar, colour: &Colour) -> BotAvatar {
    BotAvatar {
        shape: avatar.shape.clone(),
        hue: colour.hue.into(),
        colour: Some(colour.name.into()),
    }
}

/// Fills `e`, a disc `size` points across, as a glossy face of that colour is
/// (`swatchBackground` in BotFace.tsx).
pub fn swatch(e: El, colour: &Colour, size: f32) -> El {
    let base = Color::srgb(colour.fill);
    let [light, mid, deep] = match colour.name {
        // The dark theme deepens these on a face; a swatch is not one, so never here.
        "white" => [0xff_ffff, 0xe5_e7f2, 0xac_b0cc].map(Color::srgb),
        _ => [mix(base, 0.66, Color::WHITE), base, mix(base, 0.78, Color::BLACK)],
    };
    // CSS runs a circle's gradient to the farthest corner of its box.
    let (x, y) = (0.32, 0.24);
    let reach = ((1.0_f32 - x).hypot(1.0 - y)) * size;
    e.fill(mid)
        .radial_gradient([x, y], reach, [(0.0, light), (0.55, mid), (1.0, deep)])
}

/// `lib/botAvatar.test.ts`, bar what `ui_faces` tests of its own drawing.
#[cfg(test)]
mod tests {
    use super::*;

    fn avatar(shape: &str, hue: f64, colour: Option<&str>) -> BotAvatar {
        BotAvatar {
            shape: shape.into(),
            hue,
            colour: colour.map(Into::into),
        }
    }

    #[test]
    fn draws_a_retired_shape_as_its_heir_and_an_unknown_one_as_round() {
        for (saved, drawn) in [
            ("organic", "round"),
            ("sun", "nub"),
            ("droplet", "round"),
            ("ghost", "ghost"),
        ] {
            assert_eq!(shape_of(&avatar(saved, 25.0, None)), drawn);
        }
    }

    #[test]
    fn reads_a_face_saved_before_colour_names_off_its_hue() {
        for (hue, name) in [(185.0, "teal"), (50.0, "orange"), (250.0, "blue")] {
            assert_eq!(colour_of(&avatar("round", hue, None)).map(|c| c.name), Some(name));
        }
        assert!(colour_of(&avatar("round", 200.0, None)).is_none());
    }

    #[test]
    fn takes_a_colours_name_over_its_hue() {
        for (hue, name) in [(80.0, "yellow"), (250.0, "grey")] {
            assert_eq!(colour_of(&avatar("round", hue, Some(name))).map(|c| c.name), Some(name));
        }
    }

    #[test]
    fn writes_the_hue_an_older_build_draws_beside_a_picked_name() {
        let yellow = COLOURS.iter().find(|c| c.name == "yellow").expect("a colour");
        let picked = with_colour(&avatar("round", 25.0, None), yellow);
        assert_eq!((picked.hue, picked.colour.as_deref()), (80.0, Some("yellow")));
    }
}
