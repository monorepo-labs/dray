//! Brand colours for the plugins whose commands are worth naming on sight.
//!
//! Greptile reviews this project's pull requests for free, so a prompt running
//! one of its commands says whose it is. The one exception to marks in the
//! text's own colour, and not the start of a scheme.

use rune::Color;
use ui_text::borrowed::parse_slash_command;

/// Greptile Green, from greptile.com/design.
const GREPTILE: u32 = 0x28e99f;

/// The brand colour a sent prompt's bubble carries, or `None` for every
/// ordinary message (`lib/pluginBrand.ts`).
///
/// Matched by a command's namespace where it has one (`greptile:review`), else
/// by its whole name: Greptile's skills arrive bare.
pub fn command_brand(text: &str) -> Option<Color> {
    let name = parse_slash_command(text)?.0.to_lowercase();
    let key = name.split(':').next().unwrap_or_default();
    matches!(key, "greptile" | "greploop" | "cli-review" | "check-pr").then(|| Color::srgb(GREPTILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn green() -> Option<Color> {
        Some(Color::srgb(0x28e99f))
    }

    #[test]
    fn tints_a_namespaced_command_from_a_plugin_we_hold_a_colour_for() {
        assert_eq!(command_brand("/greptile:review"), green());
        assert_eq!(command_brand("/greptile:review focus on the auth changes"), green());
    }

    // The same vendor's skills are symlinked into ~/.claude/skills, so they carry
    // no namespace and are matched by name.
    #[test]
    fn tints_the_same_vendors_bare_named_skills() {
        for text in ["/greploop", "/cli-review main", "/check-pr 173"] {
            assert_eq!(command_brand(text), green(), "{text}");
        }
    }

    #[test]
    fn leaves_every_other_message_alone() {
        for text in [
            "/review",
            "/railway:deploy",
            "run /greptile:review for me",
            "",
            "/",
            "//greptile",
            "/valueOf",
        ] {
            assert_eq!(command_brand(text), None, "{text}");
        }
    }
}
