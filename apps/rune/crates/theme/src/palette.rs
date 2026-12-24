//! Which palettes there are, which mode each is drawn in, and where the window
//! is glass (`lib/theme.ts`, `hooks/useGlass.ts`).

/// A palette, by the id the app stores. In the order the picker shows them.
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

    /// Where the id is kept.
    pub const KEY: &str = "ade.theme";

    pub const fn id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Catppuccin => "catppuccin",
            Self::Cobalt2 => "cobalt2",
            Self::OneDarkPro => "one-dark-pro",
            Self::Gruvbox => "gruvbox",
        }
    }

    /// The name under its swatch.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Dray",
            Self::Catppuccin => "Catppuccin",
            Self::Cobalt2 => "Cobalt2",
            Self::OneDarkPro => "One Dark Pro",
            Self::Gruvbox => "Gruvbox",
        }
    }

    /// Whose palette it is, and where it is from. `None` for our own.
    pub const fn credit(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Default => None,
            Self::Catppuccin => Some(("Catppuccin", "https://github.com/catppuccin/catppuccin")),
            // The VS Code port and not `wesbos/cobalt2`, which carries no licence.
            Self::Cobalt2 => Some(("Cobalt2", "https://github.com/wesbos/cobalt2-vscode")),
            Self::OneDarkPro => Some(("One Dark Pro", "https://github.com/Binaryify/OneDark-Pro")),
            Self::Gruvbox => Some(("gruvbox", "https://github.com/morhetz/gruvbox")),
        }
    }

    pub fn from_id(id: &str) -> Option<Palette> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    /// What a stored id draws. One no longer shipped, or none, is the default.
    pub fn coerce(id: Option<&str>) -> Palette {
        id.and_then(Self::from_id).unwrap_or_default()
    }

    /// The other two have no light side upstream, so they are always drawn dark.
    pub const fn has_light(self) -> bool {
        !matches!(self, Self::Cobalt2 | Self::OneDarkPro)
    }

    /// Whether it gives up its glass once nothing is behind the window. Every
    /// palette does today; one whose backdrop is worth layering over would not.
    const fn flat_in_full_screen(self) -> bool {
        true
    }

    /// The next one round, for the shortcut that steps through them.
    pub fn next(self) -> Palette {
        let at = Self::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }
}

/// Light or dark as the reader chose it, which is not always what is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    Light,
    #[default]
    Dark,
    System,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Self::Light, Self::Dark, Self::System];

    /// Where the choice is kept, as chosen: a dark-only palette draws dark over
    /// it and leaves it alone, or a light reader would lose light for good.
    pub const KEY: &str = "ade.mode";

    pub const fn id(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }

    /// What is stored, or dark where that is nothing we know.
    pub fn coerce(id: Option<&str>) -> Mode {
        let known = Self::ALL.into_iter().find(|m| Some(m.id()) == id);
        known.unwrap_or_default()
    }
}

/// The mode `palette` can really draw, given the one asked for.
pub fn mode_for(palette: Palette, mode: Mode) -> Mode {
    if palette.has_light() { mode } else { Mode::Dark }
}

/// Whether `palette` is drawn dark under the reader's chosen `mode`.
pub fn is_dark(palette: Palette, mode: Mode, system_dark: bool) -> bool {
    match mode_for(palette, mode) {
        Mode::Light => false,
        Mode::Dark => true,
        Mode::System => system_dark,
    }
}

/// What the mode shortcut stores: the opposite of what is on screen. `None` on
/// a palette with nothing to flip to.
pub fn flipped(palette: Palette, dark: bool) -> Option<Mode> {
    let other = if dark { Mode::Light } else { Mode::Dark };
    palette.has_light().then_some(other)
}

/// Whether the app stays layered in full screen. Never in light, whose veils are
/// black and read as a smudge with nothing behind them.
pub fn keeps_glass_in_full_screen(palette: Palette, dark: bool) -> bool {
    dark && !palette.flat_in_full_screen()
}

/// Whether a windowed app drops its glass too. Dray dark alone: its page is near
/// black, and the desktop through it read as a grey wash.
pub fn flat_when_windowed(palette: Palette, dark: bool) -> bool {
    palette == Palette::Default && dark
}

/// Whether the window is glass. A Mac's alone: nothing is behind the others.
pub fn is_glass(mac: bool, palette: Palette, dark: bool, full_screen: bool) -> bool {
    mac && if full_screen {
        keeps_glass_in_full_screen(palette, dark)
    } else {
        !flat_when_windowed(palette, dark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX_HTML: &str = include_str!("../../../../desktop/index.html");
    const THEME_TS: &str = include_str!("../../../../desktop/src/lib/theme.ts");

    #[test]
    fn coerce_takes_every_theme_on_offer() {
        for p in Palette::ALL {
            assert_eq!(Palette::coerce(Some(p.id())), p);
        }
    }

    #[test]
    fn coerce_lands_a_retired_id_back_on_the_same_palette() {
        assert_eq!(Palette::coerce(Some("neutral")), Palette::Default);
        assert_eq!(Palette::coerce(Some("shadcn")), Palette::Default);
        assert_eq!(Palette::default().id(), "default");
    }

    #[test]
    fn coerce_falls_back_on_an_unknown_value_or_an_empty_store() {
        assert_eq!(Palette::coerce(None), Palette::default());
        assert_eq!(Palette::coerce(Some("slate")), Palette::default());
    }

    #[test]
    fn full_screen_glass_is_off_for_every_theme_shipped_today() {
        for p in Palette::ALL {
            assert!(!keeps_glass_in_full_screen(p, true), "{p:?}");
        }
    }

    #[test]
    fn full_screen_glass_is_off_in_light_whatever_the_theme_says() {
        assert!(!keeps_glass_in_full_screen(Palette::Catppuccin, false));
        assert!(!keeps_glass_in_full_screen(Palette::Gruvbox, false));
    }

    #[test]
    fn mode_for_passes_the_mode_through_where_the_theme_has_both() {
        assert!(Palette::Catppuccin.has_light());
        assert_eq!(mode_for(Palette::Catppuccin, Mode::Light), Mode::Light);
        assert_eq!(mode_for(Palette::Gruvbox, Mode::System), Mode::System);
    }

    #[test]
    fn mode_for_forces_dark_for_a_theme_with_no_light_palette() {
        for p in [Palette::Cobalt2, Palette::OneDarkPro] {
            assert!(!p.has_light());
            for mode in Mode::ALL {
                assert_eq!(mode_for(p, mode), Mode::Dark, "{p:?} {mode:?}");
            }
        }
    }

    #[test]
    fn mode_for_lets_the_default_reach_light() {
        assert!(Palette::default().has_light());
        assert_eq!(mode_for(Palette::default(), Mode::Light), Mode::Light);
    }

    #[test]
    fn mode_for_passes_light_through_for_every_theme_that_does_not_opt_out() {
        for p in Palette::ALL.into_iter().filter(|p| p.has_light()) {
            assert_eq!(mode_for(p, Mode::Light), Mode::Light);
        }
    }

    #[test]
    fn the_react_app_names_the_same_dark_only_themes() {
        let list = INDEX_HTML
            .split_once("var darkOnly = [")
            .expect("index.html's darkOnly list");
        let list = list.1.split_once(']').expect("its end").0;
        let mut ids: Vec<_> = list.split(',').map(|id| id.trim().trim_matches('"')).collect();
        ids.sort_unstable();
        let mut ours: Vec<_> = Palette::ALL
            .into_iter()
            .filter(|p| !p.has_light())
            .map(Palette::id)
            .collect();
        ours.sort_unstable();
        assert_eq!(ids, ours);
    }

    #[test]
    fn a_dark_only_themes_mode_is_read_back_as_chosen() {
        assert_eq!(Palette::coerce(Some("cobalt2")), Palette::Cobalt2);
        assert_eq!(Mode::coerce(Some("light")), Mode::Light);
    }

    #[test]
    fn a_fresh_install_opens_on_dray_dark_and_a_stored_system_is_kept() {
        assert_eq!(
            (Palette::coerce(None), Mode::coerce(None)),
            (Palette::Default, Mode::Dark)
        );
        assert_eq!(Mode::coerce(Some("system")), Mode::System);
        assert_eq!(Mode::coerce(Some("sepia")), Mode::Dark);
    }

    #[test]
    fn a_dark_only_theme_is_drawn_dark_whatever_the_reader_chose() {
        assert!(is_dark(Palette::Cobalt2, Mode::Light, false));
        assert!(!is_dark(Palette::Default, Mode::Light, true));
    }

    #[test]
    fn system_follows_the_os_only_where_the_theme_has_both() {
        assert!(is_dark(Palette::Gruvbox, Mode::System, true));
        assert!(!is_dark(Palette::Gruvbox, Mode::System, false));
        assert!(is_dark(Palette::OneDarkPro, Mode::System, false));
    }

    #[test]
    fn the_list_leads_with_the_default_and_repeats_nothing() {
        assert_eq!(Palette::ALL[0], Palette::default());
        for (i, a) in Palette::ALL.iter().enumerate() {
            assert!(Palette::ALL[i + 1..].iter().all(|b| a.id() != b.id()));
        }
    }

    #[test]
    fn every_ported_palette_is_credited() {
        for p in Palette::ALL.into_iter().filter(|p| *p != Palette::Default) {
            let (name, url) = p.credit().expect("a credit");
            assert!(!name.is_empty() && url.starts_with("https://"), "{p:?}");
        }
    }

    /// The table here is a copy, so a theme added, renamed or moved there fails here.
    #[test]
    fn the_list_is_the_react_apps() {
        let table = THEME_TS.split_once("export const THEMES").expect("the table").1;
        let table = table.split_once("\n];").expect("its end").0;
        let after = |key: &str| -> Vec<&str> {
            let quoted = |rest: &'static str| rest.split('"').next();
            table.split(key).skip(1).filter_map(quoted).collect()
        };
        assert_eq!(after("id: \""), Palette::ALL.map(Palette::id));
        assert_eq!(after(" label: \""), Palette::ALL.map(Palette::label));
        let credits: Vec<_> = Palette::ALL.into_iter().filter_map(Palette::credit).collect();
        assert_eq!(after("url: \""), credits.iter().map(|c| c.1).collect::<Vec<_>>());
        assert_eq!(table.matches("flatInFullscreen: true").count(), Palette::ALL.len());
    }

    #[test]
    fn stepping_wraps_round() {
        let mut at = Palette::Default;
        for want in [1, 2, 3, 4, 0] {
            at = at.next();
            assert_eq!(at, Palette::ALL[want]);
        }
    }

    #[test]
    fn flipping_goes_by_what_is_on_screen() {
        assert_eq!(flipped(Palette::Default, true), Some(Mode::Light));
        assert_eq!(flipped(Palette::Gruvbox, false), Some(Mode::Dark));
        assert_eq!(flipped(Palette::Cobalt2, true), None);
    }

    #[test]
    fn glass_is_a_macs_window_and_nothing_elses() {
        let glass = |mac, p, dark, full| is_glass(mac, p, dark, full);
        assert!(glass(true, Palette::Gruvbox, true, false));
        assert!(glass(true, Palette::Default, false, false));
        assert!(!glass(true, Palette::Default, true, false));
        for p in Palette::ALL {
            for dark in [true, false] {
                assert!(!glass(true, p, dark, true), "{p:?} in full screen");
                assert!(!glass(false, p, dark, false), "{p:?} off a Mac");
            }
        }
    }
}
