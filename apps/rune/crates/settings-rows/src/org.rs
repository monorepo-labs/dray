use rune::{Color, El, TextStyle, oklch, row, text};
use ui_base::dray_core::org_link::LinkedOrg;
use ui_base::kit::Look;
use ui_base::{fade, radius, type_};

/// Tailwind's blue-500, orange-500, emerald-600, violet-500, pink-500 and cyan-600.
const BADGES: [(f32, f32, f32); 6] = [
    (0.623, 0.214, 259.815),
    (0.705, 0.213, 47.604),
    (0.596, 0.145, 163.225),
    (0.606, 0.25, 292.717),
    (0.656, 0.241, 354.308),
    (0.609, 0.126, 221.723),
];

/// Which of them an org has, kept across launches by hashing its id rather
/// than by its place in the list, which moves as orgs come and go. React's is
/// `lib/serverOrgs.ts`, the `machines` job's: use that one once it is in.
fn badge_of(id: &str) -> usize {
    // `for (const c of id)` walks characters, and `charCodeAt(0)` is each one's first unit.
    let unit = |c: char| c.encode_utf16(&mut [0; 2])[0] as i32;
    let hash = id.chars().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(unit(c)));
    hash.unsigned_abs() as usize % BADGES.len()
}

/// `(name.trim()[0] ?? "N").toUpperCase()`. Past the basic plane JavaScript's
/// `[0]` is half a character, which a browser draws as the replacement mark.
fn initial(name: Option<&str>) -> String {
    match name.and_then(|n| n.trim().chars().next()) {
        None => "N".into(),
        Some(c) if c.len_utf16() > 1 => char::REPLACEMENT_CHARACTER.into(),
        Some(c) => c.to_uppercase().collect(),
    }
}

/// An org's initial on its colour, or N for no organization.
pub fn org_badge(look: &Look, org: Option<&LinkedOrg>) -> El {
    let c = &look.c;
    let (fill, ink) = match org {
        Some(org) => {
            let (l, chroma, hue) = BADGES[badge_of(&org.id)];
            (oklch(l, chroma, hue), Color::WHITE)
        }
        None => (fade(c.foreground, 0.8), c.background),
    };
    let style = TextStyle {
        size: 10.0,
        line_height: 12.0,
        ..type_::semibold(type_::TINY)
    };
    row()
        .size(16.0, 16.0)
        .a11y_hidden()
        .center()
        .radius(radius::SM)
        .fill(fill)
        .child(text(initial(org.map(|o| o.name.as_str()))).font(style).color(ink))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// React's `badgeOf`, run over the same ids.
    #[test]
    fn an_org_has_the_colour_the_other_clients_give_it() {
        for (id, badge) in SEEDS {
            assert_eq!(badge_of(id), badge, "{id}");
        }
    }

    #[test]
    fn an_initial_is_the_names_first_letter() {
        assert_eq!(initial(Some("  acme")), "A");
        assert_eq!(initial(Some("ßeta")), "SS");
        assert_eq!(initial(Some("   ")), "N");
        assert_eq!(initial(Some("🙂 team")), "\u{fffd}");
        assert_eq!(initial(None), "N");
    }

    const SEEDS: [(&str, usize); 6] = [
        ("a", 1),
        ("org_monorepo", 2),
        ("org_acme", 1),
        ("01a2a68c-c95f-73a2-beb9-582b1f2e09cf", 5),
        ("Ünïcode 🙂", 5),
        ("", 0),
    ];
}
