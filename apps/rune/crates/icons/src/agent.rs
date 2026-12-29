use dray_core::harness::Harness;
use rune::{Color, El, Icon, row, text};
use ui_theme::type_;

use crate::{Ink, art, logo, named};

/// Claude's own rust: a brand's colour, so no palette moves it.
pub const CLAUDE_RUST: u32 = 0xd97757;

/// The mark for a session's agent (`AgentIcon.tsx`).
///
/// In the ink of the text beside it, so a row of muted chrome stays quiet.
/// [`AgentIcon::brand`] is for where the mark is the subject: the agent picker.
#[derive(Clone, Copy, Debug)]
pub struct AgentIcon<'a> {
    harness: Harness,
    brand: bool,
    label: Option<&'a str>,
    icon: Option<&'a str>,
}

impl<'a> AgentIcon<'a> {
    /// A session's agent, drawn in the ink [`AgentIcon::el`] is given.
    pub fn new(harness: Harness) -> Self {
        Self {
            harness,
            brand: false,
            label: None,
            icon: None,
        }
    }

    /// In the agent's own colours, where it has any.
    pub fn brand(mut self) -> Self {
        self.brand = true;
        self
    }

    /// What a server says of an agent the reader added: its name, and its
    /// registry icon as a `data:` URL.
    pub fn added(mut self, label: Option<&'a str>, icon: Option<&'a str>) -> Self {
        self.label = label;
        self.icon = icon;
        self
    }

    /// Draws it `size` square.
    pub fn el(self, size: f32, ink: impl Into<Ink>) -> El {
        let ink = ink.into();
        let (glyph, ink, label) = match self.harness {
            Harness::Acp(id) => return added(self.label.unwrap_or(id), self.icon, size, ink),
            Harness::Codex => (&logo::OPEN_AI, ink, "OpenAI"),
            Harness::Pi => (&logo::PI, ink, "pi"),
            Harness::Omp if self.brand => (&logo::OMP_BRAND, ink, "omp"),
            Harness::Omp => (&logo::OMP, ink, "omp"),
            Harness::Fx => (&logo::FX, ink, "fx"),
            Harness::Grok => (&logo::GROK, ink, "Grok"),
            Harness::OpenCode => (&logo::OPEN_CODE, ink, "OpenCode"),
            Harness::Antigravity if self.brand => (&logo::ANTIGRAVITY_BRAND, ink, "Antigravity"),
            Harness::Antigravity => (&logo::ANTIGRAVITY, ink, "Antigravity"),
            Harness::ClaudeCode | Harness::Other(_) if self.brand => {
                (&logo::CLAUDE, ink.at(Color::srgb(CLAUDE_RUST)), "Claude")
            }
            Harness::ClaudeCode | Harness::Other(_) => (&logo::CLAUDE, ink, "Claude"),
        };
        named(glyph, size, ink, label)
    }
}

/// An added agent: its registry icon as a stencil in the text's colour, else
/// its first letter on a tile, so two of them still read apart.
fn added(label: &str, picture: Option<&str>, size: f32, ink: Ink) -> El {
    let slot = row().size(size, size).center().shrink_by(0.0).role("img").label(label);
    // An empty one is as good as none, as React's truthiness has it.
    let Some(url) = picture.filter(|url| !url.is_empty()) else {
        let letter: String = label.chars().take(1).flat_map(char::to_uppercase).collect();
        let font = rune::TextStyle {
            line_height: 9.0,
            ..type_::semibold(rune::TextStyle::new(9.0, 400.0))
        };
        return ink
            .fill(slot.radius(4.0), 0.15)
            .child(ink.on(text(letter).font(font)).a11y_hidden());
    };
    match art(url) {
        Some(art) => slot.child(art.stencil(size, ink)),
        // A mask that won't load hides what it masks.
        None => slot,
    }
}

/// The mark for one of fx's providers: `codex`, `grok`, else the gateway's.
pub fn provider_glyph(provider: &str) -> &'static Icon {
    match provider {
        "codex" => &logo::OPEN_AI,
        "grok" => &logo::GROK,
        _ => &logo::VERCEL,
    }
}
