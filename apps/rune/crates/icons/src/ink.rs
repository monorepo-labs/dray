use rune::{Color, El};
use ui_theme::fade;

/// What a mark is drawn in. A plain [`Color`] does, wherever nothing lights it.
#[derive(Clone, Copy, Debug)]
pub struct Ink {
    rest: Color,
    lit: Option<Color>,
}

impl From<Color> for Ink {
    fn from(rest: Color) -> Self {
        Self { rest, lit: None }
    }
}

impl Ink {
    /// `rest`, and `lit` while the hover group around it is lit: a menu's row.
    /// Set here because a mark of several parts has no one colour to set after.
    pub fn lit(rest: Color, lit: Color) -> Self {
        Self { rest, lit: Some(lit) }
    }

    /// Its own colour at rest, still lit as the row says.
    pub(crate) fn at(self, rest: Color) -> Self {
        Self { rest, ..self }
    }

    /// Colours a glyph or words.
    pub fn on(self, e: El) -> El {
        let e = e.color(self.rest);
        match self.lit {
            Some(lit) => e.group_color(lit),
            None => e,
        }
    }

    /// Fills a shape, at `alpha` of itself.
    pub(crate) fn fill(self, e: El, alpha: f32) -> El {
        let e = e.fill(fade(self.rest, alpha));
        match self.lit {
            Some(lit) => e.group_fill(fade(lit, alpha)),
            None => e,
        }
    }

    /// For a picture's stencil, which Rune draws in one colour whatever lights it.
    pub(crate) fn at_rest(self) -> Color {
        self.rest
    }
}
