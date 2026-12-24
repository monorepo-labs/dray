//! The terminal's colours, read off the app's look as the React app reads them
//! off the page.

use rune::Color;
use terminal::{Rgb, TerminalTheme};
use ui_theme::Theme as Look;

/// Black to white, then their bright halves.
const DARK: [u32; 16] = [
    0x3f4451, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xd7dae0, 0x5c6370, 0xef7b86, 0xa5d68a,
    0xf0cd8c, 0x74bdf7, 0xd58ce8, 0x6ac7d2, 0xffffff,
];
const LIGHT: [u32; 16] = [
    0x383a42, 0xe45649, 0x50a14f, 0xc18401, 0x4078f2, 0xa626a4, 0x0184bc, 0xa0a1a7, 0x4f525e, 0xe06c75, 0x3e953a,
    0xa86f00, 0x2f6be0, 0x9a1d98, 0x0077a8, 0x202227,
];

/// Every colour the terminal draws with.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub background: Rgb,
    pub foreground: Rgb,
    /// The selection laid on the background.
    pub selection: Rgb,
    pub ansi: [Rgb; 16],
    pub dark: bool,
}

const fn hex(v: u32) -> Rgb {
    Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// `top` over `under` at `alpha`, in the bytes a canvas mixes.
pub(crate) fn blend(under: Rgb, top: Rgb, alpha: f32) -> Rgb {
    let mix = |u: u8, t: u8| (u as f32 + (t as f32 - u as f32) * alpha).round() as u8;
    Rgb::new(mix(under.r, top.r), mix(under.g, top.g), mix(under.b, top.b))
}

impl Theme {
    /// The sheet's own colours in `look`, so every palette and mode carries over.
    pub fn of(look: &Look) -> Theme {
        let layers = ["--background", "--surface-frame", "--surface-sheet"];
        let background = layers.iter().fold(hex(0), |under, name| {
            let layer = look.var(name);
            // A canvas keeps a colour's strength in a byte.
            let strength = (layer.a * 255.0).round() / 255.0;
            blend(under, Rgb::from_rune(layer.alpha(1.0)), strength)
        });
        Theme::new(background.to_rune(), look.c.foreground)
    }

    /// The colours for a page of `background` and `foreground`, both opaque.
    pub fn new(background: Color, foreground: Color) -> Theme {
        let (background, foreground) = (Rgb::from_rune(background), Rgb::from_rune(foreground));
        let Rgb { r, g, b } = background;
        let dark = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0 < 0.5;
        let selection = match dark {
            true => blend(background, hex(0xffffff), 0x33 as f32 / 255.0),
            false => blend(background, hex(0), 0x26 as f32 / 255.0),
        };
        Theme {
            background,
            foreground,
            selection,
            ansi: (if dark { DARK } else { LIGHT }).map(hex),
            dark,
        }
    }

    pub(crate) fn core(&self) -> TerminalTheme {
        TerminalTheme {
            dark: self.dark,
            fg: self.foreground,
            bg: self.background,
            cursor: self.foreground,
            // Ours is drawn by the row, never by the emulator.
            selection_alpha: 0.0,
            ansi_base: self.ansi,
        }
    }

    /// `drawBoldTextInBrightColors`: a bold cell's dark half turns bright.
    pub(crate) fn bright(&self, color: Rgb) -> Rgb {
        if color == self.foreground || color == self.background {
            return color;
        }
        match self.ansi[..8].iter().position(|c| *c == color) {
            Some(i) => self.ansi[i + 8],
            None => color,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_theme::Palette;

    #[test]
    fn light_and_dark_by_the_background() {
        let dark = Theme::new(Color::srgb(0x1e1e1e), Color::srgb(0xeeeeee));
        assert!(dark.dark);
        assert_eq!(dark.ansi[1], hex(0xe06c75));
        assert_eq!(dark.selection, hex(0x4b4b4b));
        let light = Theme::new(Color::srgb(0xffffff), Color::srgb(0x111111));
        assert!(!light.dark);
        assert_eq!(light.ansi[1], hex(0xe45649));
        assert_eq!(light.selection, hex(0xd9d9d9));
    }

    #[test]
    fn every_palette_gives_readable_ink() {
        for palette in Palette::ALL {
            for dark in [true, false] {
                let look = Look::new(palette, dark, false);
                let theme = Theme::of(&look);
                assert_eq!(theme.dark, look.dark, "{palette:?}");
                assert_ne!(theme.background, theme.foreground);
            }
        }
    }

    #[test]
    fn bold_turns_the_dark_half_bright() {
        let theme = Theme::new(Color::srgb(0), Color::srgb(0xffffff));
        assert_eq!(theme.bright(theme.ansi[1]), theme.ansi[9]);
        assert_eq!(theme.bright(theme.ansi[9]), theme.ansi[9]);
        assert_eq!(theme.bright(hex(0x123456)), hex(0x123456));
    }
}
