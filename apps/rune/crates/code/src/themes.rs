//! The colours code is read in (`lib/codeTheme.ts`, `hooks/useCodeTheme.ts`):
//! a light and a dark Shiki theme, picked apart from the app's own palette.

use ui_theme::Palette;

use crate::highlight::ThemeAt;

/// Two Shiki themes, one for each mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub light: &'static str,
    pub dark: &'static str,
}

/// One choice of the picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeTheme {
    /// What is stored under [`CODE_THEME_KEY`].
    pub id: &'static str,
    pub label: &'static str,
    pub pair: Pair,
}

/// Where the choice is stored.
pub const CODE_THEME_KEY: &str = "ade.codeTheme";

const fn theme(id: &'static str, label: &'static str, light: &'static str, dark: &'static str) -> CodeTheme {
    CodeTheme {
        id,
        label,
        pair: Pair { light, dark },
    }
}

/// The picker's choices, the default first. Its pair stands for `auto` where
/// the app's palette has no Shiki counterpart.
pub const CODE_THEMES: [CodeTheme; 13] = [
    theme("auto", "Match app theme", "pierre-light", "pierre-dark"),
    theme("pierre", "Pierre", "pierre-light", "pierre-dark"),
    theme("github", "GitHub", "github-light", "github-dark"),
    theme("vitesse", "Vitesse", "vitesse-light", "vitesse-dark"),
    theme("one", "One", "one-light", "one-dark-pro"),
    theme(
        "material",
        "Material",
        "material-theme-lighter",
        "material-theme-palenight",
    ),
    theme("rose-pine", "Rosé Pine", "rose-pine-dawn", "rose-pine-moon"),
    theme("catppuccin", "Catppuccin", "catppuccin-latte", "catppuccin-mocha"),
    // Nord has no light mode, so its light side is a neutral.
    theme("nord", "Nord", "min-light", "nord"),
    theme("night-owl", "Night Owl", "night-owl-light", "night-owl"),
    theme("gruvbox", "Gruvbox", "gruvbox-light-medium", "gruvbox-dark-medium"),
    theme("tokyo-night", "Tokyo Night", "min-light", "tokyo-night"),
    theme("solarized", "Solarized", "solarized-light", "solarized-dark"),
];

/// The pair for a stored id. One this build does not know reads as `auto`,
/// which answers for the app's palette.
pub fn code_theme_pair(id: &str, palette: Palette) -> Pair {
    let id = match id {
        "auto" => match palette {
            Palette::Catppuccin => "catppuccin",
            Palette::Gruvbox => "gruvbox",
            Palette::OneDarkPro => "one",
            // Shiki has no Cobalt2; this is its one navy.
            Palette::Cobalt2 => "night-owl",
            Palette::Default => "pierre",
        },
        id => id,
    };
    let found = CODE_THEMES.iter().find(|t| t.id == id);
    found.unwrap_or(&CODE_THEMES[0]).pair
}

/// The stored choice, or `auto`.
pub fn stored_code_theme(stored: Option<&str>) -> &'static CodeTheme {
    let found = CODE_THEMES.iter().find(|t| Some(t.id) == stored);
    found.unwrap_or(&CODE_THEMES[0])
}

impl Pair {
    pub(crate) fn at(self, dark: bool) -> ThemeAt {
        let name = if dark { self.dark } else { self.light };
        ThemeAt::named(name).expect("colours.txt has every theme")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(id: &str) -> Pair {
        code_theme_pair(id, Palette::Default)
    }

    #[test]
    fn auto_is_the_app_theme_not_the_mode_alone() {
        assert_eq!(code_theme_pair("auto", Palette::Catppuccin), picked("catppuccin"));
        assert_eq!(code_theme_pair("auto", Palette::Gruvbox), picked("gruvbox"));
        assert_eq!(code_theme_pair("auto", Palette::OneDarkPro), picked("one"));
        assert_eq!(code_theme_pair("auto", Palette::Default), picked("pierre"));
    }

    #[test]
    fn every_app_theme_has_a_pair_the_picker_holds() {
        for palette in Palette::ALL {
            let pair = code_theme_pair("auto", palette);
            assert!(CODE_THEMES.iter().any(|t| t.pair == pair), "{palette:?}");
        }
    }

    #[test]
    fn an_id_no_longer_shipped_is_the_default() {
        assert_eq!(picked("moonlight"), picked("pierre"));
        assert_eq!(stored_code_theme(Some("moonlight")).id, "auto");
        assert_eq!(stored_code_theme(None).id, "auto");
        assert_eq!(stored_code_theme(Some("nord")).id, "nord");
    }

    #[test]
    fn every_pair_has_its_colours() {
        for theme in CODE_THEMES {
            let [light, dark] = [false, true].map(|dark| theme.pair.at(dark).chrome());
            assert_ne!(light.bg, dark.bg, "{}", theme.id);
        }
    }
}
