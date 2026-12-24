use std::collections::HashSet;

use rune::{Color, color::oklch_wide};
use ui_theme::css::mix_oklab;

use super::*;

fn face(shape: &str, hue: f32, colour: Option<&str>) -> Avatar {
    Avatar {
        shape: shape.into(),
        hue,
        colour: colour.map(Into::into),
    }
}

fn colour(shape: &str, hue: f32, colour: Option<&str>) -> Option<&'static str> {
    face(shape, hue, colour).colour().map(|c| c.name)
}

#[test]
fn draws_every_shape_it_offers() {
    for shape in &SHAPES {
        assert!(!rune::Path::from_svg(shape.path).is_empty(), "{}", shape.name);
        assert!(shape.eyes[1] > 0.0);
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
        assert_eq!(face(saved, 25.0, None).shape().name, drawn);
    }
}

#[test]
fn reads_a_face_saved_before_colour_names_off_its_hue() {
    assert_eq!(colour("round", 185.0, None), Some("teal"));
    assert_eq!(colour("round", 50.0, None), Some("orange"));
    assert_eq!(colour("round", 250.0, None), Some("blue"));
}

#[test]
fn takes_a_colours_name_over_its_hue() {
    assert_eq!(colour("round", 80.0, Some("yellow")), Some("yellow"));
    assert_eq!(colour("round", 250.0, Some("grey")), Some("grey"));
}

#[test]
fn names_no_colour_for_a_bare_hue_and_paints_it_near_the_palettes_lightness() {
    assert_eq!(colour("round", 200.0, None), None);
    assert_eq!(face("round", 200.0, None).fill(), oklch_wide(0.68, 0.15, 200.0));
}

#[test]
fn writes_the_hue_an_older_build_draws_beside_a_picked_name() {
    let yellow = COLOURS.iter().find(|c| c.name == "yellow").unwrap();
    let picked = face("round", 25.0, None).with_colour(yellow);
    assert_eq!(picked, face("round", 80.0, Some("yellow")));
}

#[test]
fn gives_ids_differing_only_at_the_end_different_colours() {
    let seeded = |i| Avatar::seeded(&format!("01a1d000-0000-7000-8000-00000000000{i}")).colour;
    let colours: HashSet<_> = (0..9).map(seeded).collect();
    assert!(colours.len() > 3);
}

#[test]
fn only_ever_picks_a_shape_and_colour_it_draws() {
    for i in 0..200 {
        let face = Avatar::seeded(&format!("seed-{i}"));
        assert_eq!(face.shape().name, face.shape);
        assert_eq!(face.colour().map(|c| c.name), face.colour.as_deref());
    }
}

/// The React app's `seededAvatar`, run over the same seeds.
#[test]
fn a_seed_draws_the_face_every_other_client_draws() {
    for (seed, shape, colour) in [
        ("a", "cloud", "red"),
        ("developer", "nub", "grey"),
        ("01a2a68c-c95f-73a2-beb9-582b1f2e09cf", "ghost", "pink"),
        ("Ünïcode 🙂", "clover", "blue"),
    ] {
        let face = Avatar::seeded(seed);
        assert_eq!(
            (face.shape.as_str(), face.colour.as_deref()),
            (shape, Some(colour)),
            "{seed}"
        );
    }
}

/// The React app's own files, which `scripts/faces.mjs` wrote ours from.
#[test]
fn holds_every_shape_eye_and_colour_as_they_are_there() {
    const SHAPES_TS: &str = include_str!("../../../../desktop/src/lib/botShapes.ts");
    const AVATAR_TS: &str = include_str!("../../../../desktop/src/lib/botAvatar.ts");
    for shape in &SHAPES {
        let [width, height, gap, centre] = shape.eyes;
        assert!(SHAPES_TS.contains(shape.path), "{}", shape.name);
        let eyes = format!(
            "{}: {{ width: {width}, height: {height}, gap: {gap}, centre: {centre} }}",
            shape.name
        );
        assert!(SHAPES_TS.contains(&eyes), "{eyes}");
    }
    assert_eq!(SHAPES_TS.matches(", centre: ").count(), SHAPES.len());
    assert_eq!(AVATAR_TS.matches("fill: \"#").count(), COLOURS.len());
    let mut after = 0;
    for c in &COLOURS {
        let line = format!(
            "{{ name: \"{}\", label: \"{}\", hue: {}, fill: \"#{:06x}\" }}",
            c.name, c.label, c.hue, c.fill
        );
        let at = AVATAR_TS.find(&line).unwrap_or_else(|| panic!("{line}"));
        assert!(at > after, "{} is out of order", c.name);
        after = at;
    }
}

#[test]
fn a_bare_hue_is_mixed_from_the_colour_css_names_and_not_the_nearest_a_screen_has() {
    let light = mix_oklab(face("round", 200.0, None).fill(), 0.66, Color::WHITE);
    assert_eq!(light.hex(), "#62cdd3ff");
}
