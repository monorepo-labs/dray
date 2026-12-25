//! The app's look: every colour, shadow, size and radius a part may use.
//!
//! Colours are read out of the React app's own `App.css` at startup ([`css`]),
//! so the five palettes match it by construction and a palette change there
//! needs no port. Nothing in this workspace writes a colour literal.

pub mod css;
pub mod motion;
mod palette;
mod scale;
mod scroll;
mod swatches;
pub mod zoom;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::OnceLock;

use rune::color::{srgb_decode, srgb_encode};
use rune::{Color, Shadow};

use css::Node;
pub use css::Sheet;
pub use palette::*;
pub use scale::*;
pub use scroll::*;
pub use swatches::swatches;

const APP_CSS: &str = include_str!("../../../../desktop/src/App.css");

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
    /// A Mac window with the system's material behind it, where raised surfaces
    /// are veils ([`is_glass`]). No palette keeps it in full screen today, so
    /// glass always has that material to lie on.
    pub glass: bool,
    pub c: Tokens,
    sheet: Rc<Sheet>,
    /// The reader's message bubble, which has a fill, an ink and tags of its own.
    bubble: Rc<Sheet>,
}

impl Theme {
    /// Resolved once for each look and kept, so asking again costs nothing.
    pub fn new(palette: Palette, dark: bool, glass: bool) -> Theme {
        thread_local! {
            static KNOWN: RefCell<HashMap<u64, Theme>> = RefCell::default();
        }
        let dark = dark || !palette.has_light();
        let key = version(palette, dark, glass);
        KNOWN.with_borrow_mut(|known| {
            known
                .entry(key)
                .or_insert_with(|| Theme::read(palette, dark, glass))
                .clone()
        })
    }

    fn read(palette: Palette, dark: bool, glass: bool) -> Theme {
        let sheet = Sheet::resolve(parsed(), &document(palette, dark, glass));
        let mut theme = Theme {
            palette,
            dark,
            glass,
            c: Tokens::read(&sheet),
            bubble: Rc::new(sheet.clone()),
            sheet: Rc::new(sheet),
        };
        theme.bubble = Rc::new(theme.element("user-bubble", &[]));
        theme
    }

    /// Changes whenever anything drawn from the theme does: a `memo` version.
    pub fn version(&self) -> u64 {
        version(self.palette, self.dark, self.glass)
    }

    /// Any other custom property, by name. Transparent where App.css has none.
    pub fn var(&self, name: &str) -> Color {
        self.sheet.color(name).unwrap_or_else(|| {
            report_unknown(name);
            Color::TRANSPARENT
        })
    }

    /// `var(--name, fallback)`: for a property only some palettes set.
    pub fn var_or(&self, name: &str, fallback: Color) -> Color {
        self.sheet.color(name).unwrap_or(fallback)
    }

    /// A `box-shadow` custom property. Empty for `none` or an unset name.
    pub fn shadow(&self, name: &str) -> Vec<Shadow> {
        self.sheet.shadow(name)
    }

    /// What App.css sets on an element of its own there: `bot-bubble` and the like.
    pub fn element(&self, class: &'static str, attrs: &[(&'static str, &'static str)]) -> Sheet {
        let node = Node {
            tag: "div",
            classes: vec![class],
            attrs: attrs.to_vec(),
        };
        self.sheet
            .inside(parsed(), &document(self.palette, self.dark, self.glass), node)
    }

    /// A property as set inside the reader's own message bubble: `background`,
    /// `color` or a custom one. `None` where the palette leaves it to the caller.
    pub fn bubble(&self, property: &str) -> Option<Color> {
        read_on(&self.bubble, property)
    }

    /// [`Theme::bubble`] for a message that runs a branded plugin's own command.
    pub fn branded_bubble(&self, brand: &str, property: &str) -> Option<Color> {
        let mut bubble = self.element("user-bubble", &[("data-brand", "")]);
        bubble.set("--brand", brand);
        read_on(&bubble, property)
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

    /// The page behind everything. On glass it lets some of the material through.
    pub fn backdrop(&self) -> Color {
        let page = self.sheet.color("--backdrop-top").unwrap_or(self.c.background);
        match self.sheet.number("--vibrancy-alpha").filter(|_| self.glass) {
            Some(share) => fade(page, share),
            None => page,
        }
    }

    /// The frame round the sheet: titlebar, sidebar and the window's edges.
    pub fn frame(&self) -> Color {
        over(self.c.frame, self.backdrop())
    }

    /// What the whole window is filled with. Flat, that is the frame, and sheets
    /// lie on top. Glass cannot be un-darkened by what lies on it, so there it is
    /// the bare page and the frame lays its own [`Theme::frame_scrim`].
    pub fn window(&self) -> Color {
        if self.glass { self.backdrop() } else { self.frame() }
    }

    /// What the frame's own pieces, and never the sheets', lay on [`Theme::window`].
    pub fn frame_scrim(&self) -> Color {
        if self.glass { self.c.frame } else { Color::TRANSPARENT }
    }

    /// The rounded card everything else is drawn on, as laid on [`Theme::window`].
    /// Flat, its veil lies on the page and not on the frame, so it is mixed here.
    pub fn sheet(&self) -> Color {
        if self.glass {
            return self.c.sheet;
        }
        over(self.c.sheet, self.backdrop())
    }

    /// The lit tab's fill: the sheet's, and opaque on glass too, since nothing
    /// laid on the frame's scrim lifts it back off.
    pub fn tab(&self) -> Color {
        if self.glass {
            return over(self.c.sheet, self.c.background);
        }
        self.sheet()
    }
}

/// Says once that App.css sets no such property anywhere, or a rename there would
/// only show as something missing. One that a palette leaves unset is no mistake.
fn report_unknown(name: &str) {
    thread_local! {
        static SEEN: RefCell<HashSet<String>> = RefCell::default();
    }
    let new = SEEN.with_borrow_mut(|seen| !seen.contains(name) && seen.insert(name.into()));
    if new && !APP_CSS.contains(&format!("{name}:")) {
        log::error!("App.css has no property {name}");
    }
}

const fn version(palette: Palette, dark: bool, glass: bool) -> u64 {
    palette as u64 * 4 + dark as u64 * 2 + glass as u64
}

fn read_on(element: &Sheet, property: &str) -> Option<Color> {
    if property.starts_with("--") {
        element.color(property)
    } else {
        element.own_color(property)
    }
}

/// The page's `<html>` and `<body>`, marked as `theme.ts` and `useGlass` mark them.
fn document(palette: Palette, dark: bool, glass: bool) -> [Node; 2] {
    let mode = if dark { "dark" } else { "light" };
    let mut html = Node {
        tag: "html",
        classes: if dark { vec!["dark"] } else { Vec::new() },
        attrs: vec![("data-theme", palette.id()), ("data-mode", mode)],
    };
    if glass {
        html.attrs.extend([("data-transparency", ""), ("data-vibrancy", "")]);
    }
    let body = Node {
        tag: "body",
        ..Node::default()
    };
    [html, body]
}

/// `top` laid over `under`, in sRGB as a browser composites.
pub fn over(top: Color, under: Color) -> Color {
    let a = top.a + under.a * (1.0 - top.a);
    if a == 0.0 {
        return Color::TRANSPARENT;
    }
    let mix = |t: f32, u: f32| srgb_decode((srgb_encode(t) * top.a + srgb_encode(u) * under.a * (1.0 - top.a)) / a);
    Color {
        r: mix(top.r, under.r),
        g: mix(top.g, under.g),
        b: mix(top.b, under.b),
        a,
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
        assert!(!Theme::new(Palette::Gruvbox, false, false).dark);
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

    /// Light on a light page is the one place a palette leaves the bubble alone.
    #[test]
    fn every_other_dark_palettes_bubble_is_its_break_card() {
        for palette in Palette::ALL.into_iter().filter(|p| *p != Palette::Default) {
            let t = Theme::new(palette, true, false);
            assert_eq!(t.bubble("background"), Some(t.var("--break-card")), "{palette:?}");
            assert_eq!(t.bubble("color"), Some(t.var("--break-ink")), "{palette:?}");
            let tag = t.bubble("--accent-mention").map(hex);
            assert_eq!(tag, Some(hex(css::oklch(0.38, 0.16, 255., 1.))), "{palette:?}");
        }
        for palette in [Palette::Catppuccin, Palette::Gruvbox] {
            let t = Theme::new(palette, false, false);
            assert_eq!(t.bubble("background"), None);
            assert_eq!(t.bubble("--accent-mention"), Some(t.c.accent_mention));
        }
    }

    #[test]
    fn a_branded_bubble_wears_the_brand_in_every_look() {
        let brand = Color::srgb(0x3fe0a0);
        for palette in Palette::ALL {
            for dark in [true, false] {
                let t = Theme::new(palette, dark, false);
                let on = |p| t.branded_bubble("#3fe0a0", p);
                let ink = Some(mix(brand, 0.2, Color::BLACK));
                assert_eq!(on("background"), Some(brand), "{palette:?} dark={dark}");
                assert_eq!(on("color"), ink, "{palette:?} dark={dark}");
                assert_eq!(on("--accent-command"), ink, "{palette:?} dark={dark}");
                // The palette's own are picked for its bubble, not for this fill.
                assert_eq!(on("--accent-mention"), Some(css::oklch(0.38, 0.16, 255.0, 1.0)));
                assert_eq!(on("--accent-issue"), Some(css::oklch(0.4, 0.18, 330.0, 1.0)));
                assert_eq!(on("--accent-session"), Some(css::oklch(0.4, 0.13, 150.0, 1.0)));
            }
        }
    }

    #[test]
    fn only_dray_light_greys_the_bots_bubble() {
        let bot = |p, dark| {
            Theme::new(p, dark, false)
                .element("bot-bubble", &[])
                .own_color("background")
        };
        assert_eq!(bot(Palette::Default, false), Some(Color::srgb(0xefefef)));
        assert_eq!(bot(Palette::Default, true), None);
        assert_eq!(bot(Palette::Gruvbox, false), None);
    }

    #[test]
    fn glass_swaps_the_raised_surfaces_for_veils() {
        for palette in Palette::ALL {
            for dark in [true, false] {
                let (t, flat) = (Theme::new(palette, dark, true), Theme::new(palette, dark, false));
                assert_eq!(t.c.card, t.var("--veil-card"));
                assert_eq!(t.c.popover, t.var("--veil-float"));
                assert_eq!(t.c.picker, t.var("--veil-panel"));
                assert_eq!(t.c.raised, t.var("--veil-raised"));
                assert_eq!(t.c.muted, t.var("--veil-strong"));
                assert_eq!(t.var("--sidebar-accent"), t.var("--veil-selected"));
                assert!(flat.c.card.a == 1.0 && flat.c.popover.a == 1.0 && flat.c.muted.a == 1.0);
                // An alias resolves where it is declared, above the element glass changes.
                assert_eq!(t.var("--accent"), flat.c.muted);
                assert_eq!(t.c.secondary, flat.c.secondary);
            }
        }
    }

    #[test]
    fn dray_lights_composer_is_white_on_glass_too() {
        assert_eq!(Theme::new(Palette::Default, false, false).c.composer, Color::WHITE);
        assert_eq!(Theme::new(Palette::Default, false, true).c.composer, Color::WHITE);
        let t = Theme::new(Palette::Gruvbox, false, true);
        assert_eq!(t.c.composer, t.var("--veil-float"));
    }

    #[test]
    fn glass_lets_each_palettes_own_share_of_the_desktop_through() {
        let alpha = |p, dark| Theme::new(p, dark, true).backdrop().a;
        assert_eq!(alpha(Palette::Gruvbox, true), 0.8);
        assert_eq!(alpha(Palette::Gruvbox, false), 0.6);
        assert_eq!(Theme::new(Palette::Gruvbox, true, false).backdrop().a, 1.0);
        // The frame's scrim closes some of it, and the sheets add nothing in dark.
        let t = Theme::new(Palette::Gruvbox, true, true);
        assert!((t.frame().a - (0.8 + 0.2 * 0.22)).abs() < 1e-5);
        assert_eq!((t.window(), t.sheet()), (t.backdrop(), Color::TRANSPARENT));
        assert_eq!(t.frame_scrim(), t.c.frame);
    }

    #[test]
    fn a_light_sheet_is_opaque_on_glass() {
        for palette in [Palette::Default, Palette::Catppuccin, Palette::Gruvbox] {
            let t = Theme::new(palette, false, true);
            assert_eq!((t.sheet().a, t.frame().a), (1.0, 1.0), "{palette:?}");
        }
    }

    /// `scale.rs` states them, since a style is a `const`. This holds it to App.css.
    #[test]
    fn the_scale_is_the_stylesheets() {
        let sheet = &Theme::new(Palette::Default, true, false).sheet;
        let near = |name: &str, ours: f32| {
            let theirs = sheet.number(name).unwrap_or(f32::NAN);
            assert!((theirs - ours).abs() < 1e-3, "{name}: {theirs}, not {ours}");
        };
        for (name, style) in [
            ("chat", type_::CHAT),
            ("code", type_::CODE),
            ("tool", type_::TOOL),
            ("ui", type_::UI),
            ("prompt", type_::PROMPT),
        ] {
            near(&format!("--text-{name}"), style.size);
            let ratio = sheet.number(&format!("--text-{name}--line-height")).unwrap_or(f32::NAN);
            assert_eq!(style.line_height, type_::line(style.size * ratio), "{name}'s line");
        }
        near("--radius-sm", radius::SM);
        near("--radius-md", radius::MD);
        near("--radius-lg", radius::LG);
        near("--radius-xl", radius::XL);
        near("--radius-2xl", radius::XXL);
        assert!(APP_CSS.contains(&format!("--titlebar-h: {}px", shell::TITLEBAR)));
        assert!(APP_CSS.contains(&format!("--traffic-lights-w: {}px", shell::TRAFFIC_LIGHTS)));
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
