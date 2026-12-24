//! The app's look: every colour, shadow, size and radius a part may use.
//!
//! Colours are read out of the React app's own `App.css` at startup ([`css`]),
//! so the five palettes match it by construction and a palette change there
//! needs no port. Nothing in this workspace writes a colour literal.

pub mod css;
mod scale;

use std::sync::OnceLock;

use rune::color::{srgb_decode, srgb_encode};
use rune::{Color, Shadow};

pub use css::Sheet;
pub use scale::*;

const APP_CSS: &str = include_str!("../../../../desktop/src/App.css");

/// A palette, by the id the app stores (`lib/theme.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Palette {
    #[default]
    Default,
    Catppuccin,
    Cobalt2,
    OneDarkPro,
    Gruvbox,
}

impl Palette {
    pub const ALL: [Palette; 5] = [
        Self::Default,
        Self::Catppuccin,
        Self::Cobalt2,
        Self::OneDarkPro,
        Self::Gruvbox,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Catppuccin => "catppuccin",
            Self::Cobalt2 => "cobalt2",
            Self::OneDarkPro => "one-dark-pro",
            Self::Gruvbox => "gruvbox",
        }
    }

    pub fn from_id(id: &str) -> Option<Palette> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    /// The other two are drawn dark whatever mode is stored.
    pub const fn has_light(self) -> bool {
        matches!(self, Self::Default | Self::Catppuccin | Self::Gruvbox)
    }
}

macro_rules! tokens {
    ($($field:ident = $var:literal),* $(,)?) => {
        /// App.css's colours, one field per custom property.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Tokens { $(#[doc = $var] pub $field: Color),* }

        impl Tokens {
            fn read(sheet: &Sheet) -> Tokens {
                Tokens { $($field: sheet.color($var).unwrap_or_else(|| {
                    log::error!("App.css has no colour {}", $var);
                    Color::srgb(0xff00ff)
                })),* }
            }

            #[cfg(test)]
            const NAMES: &'static [&'static str] = &[$($var),*];
        }
    };
}

tokens! {
    background = "--background",
    foreground = "--foreground",
    card = "--card",
    popover = "--popover",
    composer = "--composer",
    picker = "--picker",
    raised = "--surface-raised",
    well = "--surface-well",
    frame = "--surface-frame",
    sheet = "--surface-sheet",
    thumb = "--surface-thumb",
    muted = "--muted",
    muted_foreground = "--muted-foreground",
    secondary = "--secondary",
    primary = "--primary",
    primary_foreground = "--primary-foreground",
    button_primary = "--button-primary",
    button_primary_foreground = "--button-primary-foreground",
    selected = "--surface-selected",
    ring = "--ring",
    destructive = "--destructive",
    border = "--border",
    input = "--input",
    hairline = "--hairline",
    hairline_strong = "--hairline-strong",
    edge_surface = "--edge-surface",
    veil_strong = "--veil-strong",
    veil_raised = "--veil-raised",
    accent_add = "--accent-add",
    accent_merged = "--accent-merged",
    accent_thinking = "--accent-thinking",
    accent_command = "--accent-command",
    accent_mention = "--accent-mention",
    accent_issue = "--accent-issue",
    accent_session = "--accent-session",
    accent_merge = "--accent-merge",
    accent_merge_hover = "--accent-merge-hover",
    accent_merge_foreground = "--accent-merge-foreground",
}

/// One resolved look: a palette in one mode.
#[derive(Clone)]
pub struct Theme {
    pub palette: Palette,
    pub dark: bool,
    /// A Mac window with the system's material behind it. Always false
    /// elsewhere: `useGlass` keeps Linux and Windows flat in every palette.
    pub glass: bool,
    pub c: Tokens,
    sheet: std::rc::Rc<Sheet>,
}

impl Theme {
    pub fn new(palette: Palette, dark: bool, glass: bool) -> Theme {
        let dark = dark || !palette.has_light();
        let sheet = Sheet::resolve(parsed(), palette.id(), dark, glass);
        Theme {
            palette,
            dark,
            glass,
            c: Tokens::read(&sheet),
            sheet: std::rc::Rc::new(sheet),
        }
    }

    /// Changes whenever anything drawn from the theme does: a `memo` version.
    pub fn version(&self) -> u64 {
        self.palette as u64 * 4 + self.dark as u64 * 2 + self.glass as u64
    }

    /// Any other custom property, by name. Transparent where App.css has none.
    pub fn var(&self, name: &str) -> Color {
        self.sheet.color(name).unwrap_or(Color::TRANSPARENT)
    }

    /// `var(--name, fallback)`: for a property only some palettes set.
    pub fn var_or(&self, name: &str, fallback: Color) -> Color {
        self.sheet.color(name).unwrap_or(fallback)
    }

    /// A `box-shadow` custom property. Empty for `none` or an unset name.
    pub fn shadow(&self, name: &str) -> Vec<Shadow> {
        self.sheet.shadow(name)
    }

    /// A property as set inside the reader's own message bubble, which carries
    /// its own fill, ink and tag colours.
    pub fn bubble(&self, property: &str) -> Option<Color> {
        self.sheet.scoped(".user-bubble", property)
    }

    /// The current row's fill in the sidebar: `--sidebar-accent`, bar light
    /// mode, where AppShell overrides it for the white frame.
    pub fn sidebar_selected(&self) -> Color {
        if self.dark {
            return self.var("--sidebar-accent");
        }
        self.sheet
            .color("--sidebar-selected")
            .unwrap_or_else(|| mix(self.c.foreground, 0.12, Color::TRANSPARENT))
    }

    /// Selected tabs and an outline button's hover (`--fill-soft`).
    pub fn fill_soft(&self) -> Color {
        self.sheet.color("--fill-soft").unwrap_or(self.c.muted)
    }

    /// The same under a button with no box of its own, fainter where the palette
    /// names no soft fill.
    pub fn fill_ghost(&self) -> Color {
        let soft = self.sheet.color("--fill-soft");
        soft.unwrap_or_else(|| fade(self.c.muted, 0.7))
    }

    /// What the window is cleared to. On glass the material shows through it.
    pub fn backdrop(&self) -> Color {
        self.sheet.color("--backdrop-top").unwrap_or(self.c.background)
    }

    /// The frame round the sheet: titlebar, sidebar and the window's edges.
    pub fn frame(&self) -> Color {
        over(self.var("--surface-frame"), self.backdrop())
    }

    /// The rounded card everything else is drawn on. Its veil lies on the
    /// backdrop, not on the frame, so it is mixed here rather than stacked.
    pub fn sheet(&self) -> Color {
        over(self.var("--surface-sheet"), self.backdrop())
    }
}

/// `top` laid over an opaque `under`, in sRGB as a browser composites.
pub fn over(top: Color, under: Color) -> Color {
    let mix = |t: f32, u: f32| srgb_decode(srgb_encode(t) * top.a + srgb_encode(u) * (1.0 - top.a));
    Color {
        r: mix(top.r, under.r),
        g: mix(top.g, under.g),
        b: mix(top.b, under.b),
        a: 1.0,
    }
}

/// `color-mix(in oklab, a p, b)`, for the mixes React writes in class names.
pub fn mix(a: Color, p: f32, b: Color) -> Color {
    css::mix_oklab(a, p, b)
}

/// Tailwind's `/80`: the colour at a share of its own opacity.
pub fn fade(c: Color, share: f32) -> Color {
    c.alpha(c.a * share)
}

fn parsed() -> &'static css::Rules {
    static RULES: OnceLock<css::Rules> = OnceLock::new();
    RULES.get_or_init(|| css::Rules::parse(APP_CSS))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(c: Color) -> String {
        c.hex()
    }

    #[test]
    fn every_token_resolves_in_every_palette_and_mode() {
        for palette in Palette::ALL {
            for dark in [true, false] {
                for glass in [true, false] {
                    let theme = Theme::new(palette, dark, glass);
                    for name in Tokens::NAMES {
                        assert!(
                            theme.sheet.color(name).is_some(),
                            "{} dark={dark} glass={glass} {name}",
                            palette.id()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn default_dark_is_the_stylesheets_own_greys() {
        let t = Theme::new(Palette::Default, true, false);
        assert_eq!(hex(t.c.background), hex(Color::srgb(0x0a0a0a)));
        assert_eq!(hex(t.c.foreground), hex(Color::srgb(0xfafafa)));
        assert_eq!(hex(t.c.card), hex(css::oklch(0.3, 0., 0., 1.)));
        // Read off the React app's own window.
        assert_eq!(hex(t.frame()), hex(Color::srgb(0x060606)));
        assert_eq!(hex(t.sheet()), hex(Color::srgb(0x191919)));
    }

    #[test]
    fn default_light_frame_and_sheet_are_white() {
        let t = Theme::new(Palette::Default, false, false);
        assert_eq!(hex(t.c.frame), hex(Color::WHITE));
        assert_eq!(hex(t.c.sheet), hex(Color::WHITE));
        assert_eq!(hex(t.sidebar_selected()), hex(Color::srgb(0xededed)));
    }

    #[test]
    fn a_dark_only_palette_ignores_light() {
        assert!(Theme::new(Palette::Cobalt2, false, false).dark);
    }

    #[test]
    fn the_bubble_keeps_its_own_fill_and_tags() {
        let t = Theme::new(Palette::Default, true, false);
        assert_eq!(
            t.bubble("background").map(hex),
            Some(hex(css::oklch(0.562, 0.17, 252., 1.)))
        );
        assert_eq!(
            t.bubble("--accent-command").map(hex),
            Some(hex(css::oklch(0.85, 0.19, 75., 1.)))
        );
    }

    #[test]
    fn shadows_parse_with_their_insets_and_spread() {
        let t = Theme::new(Palette::Default, false, false);
        let composer = t.shadow("--shadow-composer");
        assert_eq!(composer.len(), 4);
        assert_eq!((composer[0].spread, composer[0].blur), (1.0, 0.0));
        assert!(t.shadow("--shadow-ring").iter().any(|s| s.inset));
        assert!(
            Theme::new(Palette::Gruvbox, true, false)
                .shadow("--shadow-card")
                .is_empty()
        );
    }
}
