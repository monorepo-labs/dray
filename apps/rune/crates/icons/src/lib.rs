//! Every icon the React app draws, as Rune icons.
//!
//! [`lucide`], [`hero`] and [`dray`] are generated from the React app's own
//! imports by `node scripts/icons.mjs`; run it again when a part needs an icon
//! React has gained since. Draw one with `rune::icon(&lucide::PLUS, 16.0)`.
//!
//! The rest are marks that depend on what they stand for: which agent, which
//! machine, how a pull request is doing. Each takes that and answers a glyph or
//! an [`El`]. What only the server knows, such as a plugin's own picture, the
//! caller passes in.

mod agent;
mod app;
mod art;
mod file;
mod generated;
mod ink;
mod machine;
mod pr;
mod sandbox;
mod subtask;
mod tracker;

pub use agent::{AgentIcon, CLAUDE_RUST, provider_glyph};
pub use app::app_icon;
pub use art::{Art, art, on_picture};
pub use file::{file_glyph, file_icon, file_pixels};
pub use generated::*;
pub use ink::Ink;
pub use machine::{Machine, ServerKind, kind_glyph, machine_glyph, machine_mark, machine_named};
pub use pr::{PrMark, checks_running};
pub use sandbox::sandbox_icon;
pub use subtask::subtask_spinner;
pub use tracker::tracker_icon;

use rune::{Color, El, Icon, el, icon};

/// Lucide's folder with `fill-current`, which the generated outline can't be given.
pub static FOLDER_FILLED: Icon = Icon::svg(
    "lucide-folder-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"></path></svg>"##,
);

/// A glyph with a name for screen readers, as an `<svg role="img">` has.
fn named(glyph: &'static Icon, size: f32, ink: impl Into<Ink>, label: impl Into<String>) -> El {
    ink.into().on(icon(glyph, size)).role("img").label(label).shrink_by(0.0)
}

/// Lines in another colour over a shape: React's `var(--card)` strokes.
fn cut(shape: &'static Icon, lines: &'static Icon, size: f32, ink: Ink, line: Color) -> El {
    el().size(size, size)
        .shrink_by(0.0)
        .child(ink.on(icon(shape, size)).absolute(0.0, 0.0))
        .child(icon(lines, size).color(line).absolute(0.0, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_generated_icon_has_a_box_to_draw_in() {
        for i in ALL {
            assert!(i.view_box().is_some(), "{} has no viewBox", i.name);
        }
    }

    // Rune fills a mask or a gradient in only for an icon with a hex colour in it.
    #[test]
    fn an_icon_with_holes_is_drawn_whole() {
        for i in ALL {
            if i.body.contains("<mask") || i.body.contains("Gradient") {
                assert!(i.body.contains("=\"#"), "{} would lose its holes", i.name);
            }
            assert!(!i.body.contains("var("), "{} names a colour Rune can't look up", i.name);
        }
    }

    #[test]
    fn the_right_panel_is_the_left_one_mirrored() {
        assert!(dray::PANEL_RIGHT.body.contains("scale(-1 1)"));
        assert!(!dray::PANEL_LEFT.body.contains("scale(-1 1)"));
    }
}
