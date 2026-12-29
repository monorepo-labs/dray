//! The colours round the code: `@pierre/diffs`' style sheet, worked out from the
//! theme's own background, text, added and deleted colours.

use rune::text::TextHighlight;
use rune::{Color, Family, TextStyle};
use rune_kit_core::syntax::{Syntax, SyntaxTheme};
use ui_theme::{Theme, type_};

use crate::highlight::{Ink, ThemeAt};
use crate::rows::Kind;
use crate::themes::{code_theme_pair, stored_code_theme};

/// `--diffs-font-fallback`: the app names no face of its own for diffs. Geist
/// Mono stands last for a machine with none of them.
const FACE: Family = Family::Named("SF Mono, Monaco, Consolas, Ubuntu Mono, Liberation Mono, Courier New, Geist Mono");

/// `text-code`, in the diff renderer's own face.
pub(crate) const FONT: TextStyle = TextStyle {
    family: FACE,
    ..type_::CODE
};
/// The read view's, smaller: there the library's own size wins over `text-code`.
pub(crate) const READ_FONT: TextStyle = TextStyle {
    size: 13.0,
    line_height: 20.0,
    ..FONT
};

/// Rune's kinds by their names in `kinds.txt`.
const KINDS: [(Syntax, &str); 17] = [
    (Syntax::Keyword, "Keyword"),
    (Syntax::String, "String"),
    (Syntax::Number, "Number"),
    (Syntax::Comment, "Comment"),
    (Syntax::Type, "Type"),
    (Syntax::Function, "Function"),
    (Syntax::Property, "Property"),
    (Syntax::Punctuation, "Punctuation"),
    (Syntax::Inserted, "Inserted"),
    (Syntax::Deleted, "Deleted"),
    (Syntax::Parameter, "Parameter"),
    (Syntax::Heading, "Heading"),
    (Syntax::Link, "Link"),
    (Syntax::Operator, "Operator"),
    (Syntax::Regex, "Regex"),
    (Syntax::Attribute, "Attribute"),
    (Syntax::Variable, "Variable"),
];

/// What every code surface is drawn in: the app's look, and the code theme
/// picked on top of it.
#[derive(Clone, Copy)]
pub struct CodeLook<'a> {
    pub app: &'a Theme,
    pub(crate) inks: Inks,
}

/// The colours alone, for rows built after the view that asked for them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inks {
    theme: ThemeAt,
    pub bg: Color,
    pub fg: Color,
    /// Line numbers and the words of a fold.
    pub number: Color,
    /// Under a fold's words.
    pub fold: Color,
    /// The bar under code that scrolls sideways.
    pub context: Color,
    /// The stripes where one side has no line, and that side's gutter.
    pub stripe: Color,
    pub stripe_gutter: Color,
    added: Tint,
    removed: Tint,
}

/// The colours of a changed line.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tint {
    /// The bar and the number.
    pub hue: Color,
    pub line: Color,
    pub gutter: Color,
    pub word: Color,
}

impl<'a> CodeLook<'a> {
    /// `stored` is what `ade.codeTheme` holds.
    pub fn new(app: &'a Theme, stored: Option<&str>) -> CodeLook<'a> {
        let dark = app.dark;
        let theme = code_theme_pair(stored_code_theme(stored).id, app.palette).at(dark);
        let chrome = theme.chrome();
        let (bg, fg) = (chrome.bg, chrome.fg);
        let ink = if dark { Color::WHITE } else { Color::BLACK };
        let pick = |light: f32, dark_: f32| if dark { dark_ } else { light };
        let tint = |hue: Option<Color>, light: u32, dark_: u32| {
            let hue = hue.unwrap_or(Color::srgb(if dark { dark_ } else { light }));
            Tint {
                hue,
                line: lab_mix(bg, pick(0.88, 0.80), hue),
                gutter: lab_mix(bg, pick(0.91, 0.85), hue),
                word: hue.alpha(pick(0.15, 0.2)),
            }
        };
        let context = lab_mix(bg, pick(0.985, 0.925), ink);
        let inks = Inks {
            theme,
            bg,
            fg,
            number: lab_mix(fg, 0.65, bg),
            fold: lab_mix(bg, pick(0.96, 0.85), ink),
            context,
            stripe: lab_mix(bg, 0.92, ink),
            stripe_gutter: lab_mix(context, pick(0.90, 0.45), bg),
            added: tint(chrome.added, 0x0dbe4e, 0x5ecc71),
            removed: tint(chrome.deleted, 0xff2e3f, 0xff6762),
        };
        CodeLook { app, inks }
    }

    /// Changes with anything these colours come from: part of a `memo` version.
    pub fn version(&self) -> (u64, usize) {
        (self.app.version(), self.inks.theme.index())
    }

    /// Code no token colours.
    pub fn plain(&self) -> Color {
        self.inks.fg
    }

    /// What code sits on.
    pub fn ground(&self) -> Color {
        self.inks.bg
    }

    /// The colours of Rune's own highlighter, for code this crate does not draw.
    pub fn syntax(&self) -> SyntaxTheme {
        KINDS.iter().fold(SyntaxTheme::neutral(self.app.dark), |all, kind| {
            all.with(kind.0, self.inks.theme.kind(kind.1).unwrap_or(self.inks.fg))
        })
    }
}

impl Inks {
    pub fn paint(&self, run: std::ops::Range<usize>, ink: Ink) -> rune::Span {
        self.theme.paint(run, ink)
    }

    pub fn tint(&self, kind: Kind) -> Option<&Tint> {
        match kind {
            Kind::Same => None,
            Kind::Added => Some(&self.added),
            Kind::Removed => Some(&self.removed),
        }
    }

    pub fn mark(&self, kind: Kind, at: std::ops::Range<usize>) -> TextHighlight {
        let word = self.tint(kind).map_or(Color::TRANSPARENT, |tint| tint.word);
        TextHighlight::new(at, word).pad(0.0).vpad(0.0).radius(3.0)
    }
}

/// `color-mix(in lab, a share, b)`, the colours weighed by their alpha as CSS does.
fn lab_mix(a: Color, share: f32, b: Color) -> Color {
    let (x, y) = (to_lab(a), to_lab(b));
    let (wa, wb) = (a.a * share, b.a * (1.0 - share));
    let alpha = wa + wb;
    if alpha <= 0.0 {
        return Color::TRANSPARENT;
    }
    from_lab(std::array::from_fn(|i| (x[i] * wa + y[i] * wb) / alpha)).alpha(alpha)
}

/// CSS Lab is relative to D50; these take linear sRGB there and back.
const TO_XYZ: [[f32; 3]; 3] = [
    [0.436_065_75, 0.385_151_5, 0.143_078_42],
    [0.222_493_18, 0.716_887, 0.060_619_81],
    [0.013_923_922, 0.097_081_32, 0.714_099_35],
];
const FROM_XYZ: [[f32; 3]; 3] = [
    [3.134_136, -1.617_386, -0.490_662_2],
    [-0.978_795_5, 1.916_254_4, 0.033_442_874],
    [0.071_955_39, -0.228_976_76, 1.405_386_1],
];
const D50: [f32; 3] = [0.964_295_7, 1.0, 0.825_104_6];
const E: f32 = 216.0 / 24389.0;
const K: f32 = 24389.0 / 27.0;

fn times(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

fn to_lab(c: Color) -> [f32; 3] {
    let xyz = times(TO_XYZ, [c.r, c.g, c.b]);
    let [x, y, z] = std::array::from_fn(|i| {
        let t = xyz[i] / D50[i];
        if t > E { t.cbrt() } else { (K * t + 16.0) / 116.0 }
    });
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

fn from_lab([l, a, b]: [f32; 3]) -> Color {
    let y = (l + 16.0) / 116.0;
    let f = [y + a / 500.0, y, y - b / 200.0];
    let xyz = std::array::from_fn(|i| {
        let cube = f[i].powi(3);
        let t = if cube > E { cube } else { (116.0 * f[i] - 16.0) / K };
        t * D50[i]
    });
    let [r, g, b] = times(FROM_XYZ, xyz).map(|c| c.clamp(0.0, 1.0));
    Color { r, g, b, a: 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runes_own_colours_follow_the_code_theme() {
        let app = Theme::new(ui_theme::Palette::Default, true, false);
        let keyword = |stored| {
            let theme = CodeLook::new(&app, stored).syntax();
            theme.spans(&[(0..1, Syntax::Keyword.into())], 0)[0].color
        };
        assert_eq!(keyword(None), Some(Color::srgb(0xff678d)));
        assert_eq!(keyword(Some("nord")), Some(Color::srgb(0x81a1c1)));
        for theme in crate::CODE_THEMES {
            let look = CodeLook::new(&app, Some(theme.id));
            assert!(
                KINDS.iter().any(|(_, name)| look.inks.theme.kind(name).is_some()),
                "{}",
                theme.id
            );
        }
    }

    /// Read off the React app in Chromium, in the default palette's dark mode.
    #[test]
    fn mixes_as_the_browser_does() {
        let look = Theme::new(ui_theme::Palette::Default, true, false);
        let code = CodeLook::new(&look, None).inks;
        let near = |c: Color, lab: [f32; 3]| {
            let got = to_lab(c);
            assert!(
                got.iter().zip(lab).all(|(a, b)| (a - b).abs() < 0.1),
                "{got:?} is not {lab:?}"
            );
        };
        near(code.removed.line, [13.512, 15.2003, 9.10757]);
        near(code.removed.gutter, [10.8194, 11.4005, 6.83066]);
        near(code.added.gutter, [12.8492, -8.21749, 3.3296]);
        near(code.fold, [17.3302, 0.0, 0.0]);
        near(code.number, [64.8356, 0.0, 0.0]);
        near(code.stripe_gutter, [6.02409, 0.0, 0.0]);
    }

    #[test]
    fn lab_comes_back_the_same() {
        for hex in [0xff2e3f, 0x07c480, 0x123456, 0xffffff, 0x000000] {
            let (a, b) = (Color::srgb(hex), from_lab(to_lab(Color::srgb(hex))));
            assert!((a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() < 1e-3);
        }
    }
}
