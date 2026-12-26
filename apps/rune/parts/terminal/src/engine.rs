//! What this part asks of a terminal emulator, which is `ui-term`'s to be
//! (`lib/terminalEngine.ts`'s `Engine`), and the colours it is given.

use std::sync::Arc;

use rune::color::srgb_encode;
use rune::{Color, El, KeyEvent, Tx};
use ui_base::theme::{Theme, over};

/// An emulator: bytes in, a screen out. Dropping it ends it.
pub trait Engine {
    /// Parses and draws `data`. `parsed` runs once it has, on any thread.
    fn feed(&mut self, data: &str, again: bool, parsed: Box<dyn FnOnce() + Send>);

    /// Back to an empty screen, scrollback and all.
    fn reset(&mut self);

    /// Fits the grid to a box, in points, and answers its rows and columns.
    fn fit(&mut self, width: f32, height: f32) -> (u16, u16);

    /// A key while the pane has the keyboard. False for one it has no use for,
    /// which is then the app's: every ⌘ chord on a Mac.
    fn key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool;

    /// The screen, filling its box: text, cursor, selection and links.
    fn draw(&self, colours: &Colours, focused: bool) -> El;
}

/// Makes one. `say` is how it speaks back, from any thread.
pub type Make = fn(say: Say) -> Box<dyn Engine>;
pub type Say = Arc<dyn Fn(Said) + Send + Sync>;

/// What an emulator tells the part.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// Bytes for the shell: keys, pastes, answers to its questions.
    Data(String),
    /// A primary click on a link, an OSC 8 one or a bare URL on the screen.
    /// `outside` says ⌘ (Ctrl elsewhere) was held.
    Link { url: String, outside: bool },
    /// The screen changed, and should be drawn again.
    Changed,
}

/// The sheet's own colours, so every palette and mode carries over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    pub background: Color,
    pub foreground: Color,
    pub cursor: Color,
    /// The character under the cursor's block.
    pub cursor_text: Color,
    pub selection: Color,
    /// The eight ANSI colours, then their bright halves.
    pub ansi: [Color; 16],
}

// One Dark's and One Light's ANSI colours, readable on either kind of sheet.
const DARK: [u32; 16] = [
    0x3f4451, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xd7dae0, 0x5c6370, 0xef7b86, 0xa5d68a,
    0xf0cd8c, 0x74bdf7, 0xd58ce8, 0x6ac7d2, 0xffffff,
];
const LIGHT: [u32; 16] = [
    0x383a42, 0xe45649, 0x50a14f, 0xc18401, 0x4078f2, 0xa626a4, 0x0184bc, 0xa0a1a7, 0x4f525e, 0xe06c75, 0x3e953a,
    0xa86f00, 0x2f6be0, 0x9a1d98, 0x0077a8, 0x202227,
];

fn lightness(c: Color) -> f32 {
    0.299 * srgb_encode(c.r) + 0.587 * srgb_encode(c.g) + 0.114 * srgb_encode(c.b)
}

/// What the sheet shows, opaque: its veil over the frame's over the page, laid
/// one on another. The sheet itself skips the frame's, so the two can differ by
/// a shade, as they do in the React app.
fn sheet(look: &Theme) -> Color {
    over(look.c.sheet, over(look.c.frame, look.c.background))
}

impl Colours {
    pub fn of(look: &Theme) -> Colours {
        let background = sheet(look);
        let dark = lightness(background) < 0.5;
        let foreground = look.c.foreground;
        Colours {
            background,
            foreground,
            cursor: foreground,
            cursor_text: background,
            selection: match dark {
                true => Color::WHITE.alpha(0x33 as f32 / 255.0),
                false => Color::BLACK.alpha(0x26 as f32 / 255.0),
            },
            ansi: if dark { DARK } else { LIGHT }.map(Color::srgb),
        }
    }
}

#[cfg(test)]
mod tests {
    use ui_base::theme::Palette;

    use super::*;

    #[test]
    fn the_grid_is_opaque_and_takes_the_ansi_set_of_its_mode() {
        for palette in Palette::ALL {
            for dark in [true, false] {
                let look = Theme::new(palette, dark, false);
                let c = Colours::of(&look);
                assert_eq!(c.background.a, 1.0, "{} {dark}", palette.id());
                assert_eq!(
                    c.ansi == DARK.map(Color::srgb),
                    look.dark,
                    "{} {dark}: {}",
                    palette.id(),
                    c.background.hex()
                );
            }
        }
    }
}
