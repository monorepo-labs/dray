use rune::{Color, El, TextStyle, oklch, row, text};
use ui_base::dray_core::org_link::LinkedOrg;
use ui_base::kit::Look;
use ui_base::servers::orgs::badge_of;
use ui_base::{fade, radius, type_};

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
            let (l, chroma, hue) = badge_of(org);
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

    #[test]
    fn an_initial_is_the_names_first_letter() {
        assert_eq!(initial(Some("  acme")), "A");
        assert_eq!(initial(Some("ßeta")), "SS");
        assert_eq!(initial(Some("   ")), "N");
        assert_eq!(initial(Some("🙂 team")), "\u{fffd}");
        assert_eq!(initial(None), "N");
    }
}
