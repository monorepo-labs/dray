//! The theme, the mode, the zoom and the window's glass, as the app holds them
//! (`useTheme.ts`, `useGlass.ts`, `zoom.ts`). The rules are in `ui_theme`.

use rune::{ColorScheme, KeyEvent, Tx};
use ui_theme::{Mode, Palette, Theme, flipped, is_dark, is_glass, mode_for, zoom};

use crate::{App, Shortcut, pressed};

/// One palette in every look a window can take, so drawing only borrows.
pub(crate) struct Looks {
    palette: Palette,
    /// Whether the system's material can be seen behind the window at all.
    material: bool,
    /// Flat then glass, each light then dark.
    all: [[Theme; 2]; 2],
}

impl Looks {
    pub(crate) fn new(palette: Palette, material: bool) -> Looks {
        let both = |glass| [false, true].map(|dark| Theme::new(palette, dark, glass));
        Looks {
            palette,
            material,
            all: [both(false), both(true)],
        }
    }
}

impl App {
    /// The theme to draw with.
    pub fn look(&self) -> &Theme {
        let (looks, dark) = (&self.looks, self.dark());
        let glass = is_glass(looks.material, looks.palette, dark, self.window.get().full_screen);
        &looks.all[glass as usize][dark as usize]
    }

    /// Light, dark or the system's, as the reader chose it. [`App::look`] says
    /// which is drawn.
    pub fn mode(&self) -> Mode {
        Mode::coerce(self.prefs.str(Mode::KEY))
    }

    fn dark(&self) -> bool {
        is_dark(self.looks.palette, self.mode(), self.window.get().system_dark)
    }

    /// Draws in `palette` without remembering it. For the reader's own pick, [`App::pick_palette`].
    pub fn set_palette(&mut self, palette: Palette) {
        self.looks = Looks::new(palette, self.looks.material);
    }

    /// Draws in `palette` from here on.
    pub fn pick_palette(&mut self, palette: Palette, tx: &mut Tx) {
        self.prefs.set(Palette::KEY, palette.id());
        self.set_palette(palette);
        // React swaps the page's colours in one paint. Rune would glide them.
        tx.instant();
    }

    /// Light, dark or the system's from here on.
    pub fn pick_mode(&mut self, mode: Mode, tx: &mut Tx) {
        self.prefs.set(Mode::KEY, mode.id());
        tx.instant();
    }

    /// How large everything is drawn, 1 being its own size.
    pub fn zoom(&self) -> f64 {
        zoom::stored(self.prefs.get(zoom::KEY).and_then(|v| v.as_f64()))
    }

    fn step_zoom(&mut self, dir: i8, tx: &mut Tx) {
        if let Some(level) = zoom::step(self.zoom(), dir) {
            self.prefs.set(zoom::KEY, level);
        }
        tx.instant();
    }

    /// What the window's own chrome and its material are dressed in. The system's
    /// only where the system decides: left to it elsewhere, the material blurs in
    /// the wrong mode and greys a light palette on a dark Mac.
    pub(crate) fn chrome(&self) -> ColorScheme {
        match mode_for(self.looks.palette, self.mode()) {
            Mode::System => ColorScheme::System,
            Mode::Light => ColorScheme::Light,
            Mode::Dark => ColorScheme::Dark,
        }
    }

    pub(crate) fn appearance_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let is = |s| pressed(self, s, key, tx);
        if is(Shortcut::ThemeNext) {
            self.pick_palette(self.looks.palette.next(), tx);
        } else if is(Shortcut::ModeToggle) {
            if let Some(mode) = flipped(self.looks.palette, self.dark()) {
                self.pick_mode(mode, tx);
            }
        } else if is(Shortcut::ZoomIn) {
            self.step_zoom(1, tx);
        } else if is(Shortcut::ZoomOut) {
            self.step_zoom(-1, tx);
        } else if is(Shortcut::ZoomReset) {
            self.step_zoom(0, tx);
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use rune::{Env, Key, Mods, Runtime};

    use super::*;

    fn window(app: App, system_dark: bool) -> Runtime<App> {
        let env = Env::new(system_dark, 1.0);
        let mut window = Runtime::new(app, crate::window::view, (1200.0, 800.0), env);
        window.frame(0.0);
        window
    }

    fn press(app: &mut App, c: char, alt: bool) {
        let mods = Mods {
            cmd: true,
            alt,
            ..Mods::default()
        };
        let key = KeyEvent {
            key: Key::Command(c),
            mods,
        };
        assert!(app.capture(&key, &mut Tx::default()), "nobody took {c}");
    }

    #[test]
    fn a_system_window_follows_the_system_as_it_changes() {
        let mut app = App::bare();
        app.prefs.set("ade.mode", "system");
        let mut window = window(app, true);
        assert!(window.state.look().dark);
        window.set_system_dark(false);
        window.frame(0.0);
        assert!(!window.state.look().dark);
        assert_eq!(window.state.chrome(), ColorScheme::System);
    }

    #[test]
    fn a_fixed_mode_and_a_dark_only_palette_ignore_the_system() {
        let mut app = App::bare();
        app.prefs.set("ade.mode", "light");
        let mut fixed = window(app, true);
        assert_eq!(
            (fixed.state.look().dark, fixed.state.chrome()),
            (false, ColorScheme::Light)
        );
        fixed.update(|app, tx| {
            app.pick_mode(Mode::System, tx);
            app.pick_palette(Palette::Cobalt2, tx);
        });
        fixed.set_system_dark(false);
        fixed.frame(0.0);
        assert_eq!(
            (fixed.state.look().dark, fixed.state.chrome()),
            (true, ColorScheme::Dark)
        );
        assert_eq!(fixed.state.mode(), Mode::System);
    }

    #[test]
    fn the_theme_chord_goes_round_every_palette_and_keeps_the_mode() {
        let mut app = App::bare();
        app.prefs.set("ade.mode", "light");
        for next in ["catppuccin", "cobalt2", "one-dark-pro", "gruvbox", "default"] {
            press(&mut app, 't', true);
            assert_eq!(app.prefs.str("ade.theme"), Some(next));
            assert_eq!(app.look().palette.id(), next);
        }
        assert_eq!(app.prefs.str("ade.mode"), Some("light"));
        assert!(!app.look().dark);
    }

    #[test]
    fn the_mode_chord_flips_what_is_on_screen() {
        let mut app = App::bare();
        app.prefs.set("ade.mode", "system");
        app.window.get_mut().system_dark = false;
        press(&mut app, 'l', true);
        assert_eq!(app.mode(), Mode::Dark);
        press(&mut app, 'l', true);
        assert_eq!(app.mode(), Mode::Light);
        app.set_palette(Palette::OneDarkPro);
        press(&mut app, 'l', true);
        assert_eq!(app.mode(), Mode::Light);
    }

    #[test]
    fn the_zoom_chords_walk_the_ladder_and_are_remembered() {
        let mut app = App::bare();
        assert_eq!(app.zoom(), 1.0);
        press(&mut app, '=', false);
        assert_eq!(app.prefs.get("ade.zoom"), Some(&serde_json::json!(1.15)));
        press(&mut app, '0', false);
        press(&mut app, '-', false);
        assert_eq!(app.zoom(), 0.85);
        app.prefs.set("ade.zoom", 9);
        assert_eq!(app.zoom(), 1.0);
        app.prefs.set("ade.zoom", 2);
        let zoomed = window(app, true);
        assert_eq!(zoomed.state.window.get().size, (600.0, 400.0));
    }

    #[test]
    fn only_a_mac_window_out_of_full_screen_is_glass() {
        let mut app = App::bare();
        app.set_palette(Palette::Gruvbox);
        assert!(!app.look().glass);
        app.looks = Looks::new(Palette::Gruvbox, true);
        assert!(app.look().glass);
        app.set_palette(Palette::Default);
        assert!(!app.look().glass, "Dray dark is flat even in a window");
        app.prefs.set("ade.mode", "light");
        assert!(app.look().glass);
        app.window.get_mut().full_screen = true;
        assert!(!app.look().glass);
    }

    #[test]
    fn a_theme_no_longer_shipped_reads_as_the_default() {
        assert_eq!(Palette::coerce(Some("shadcn")), Palette::Default);
        assert_eq!(App::bare().mode(), Mode::Dark);
    }
}
