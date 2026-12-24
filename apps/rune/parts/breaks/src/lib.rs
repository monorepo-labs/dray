//! The break reminder: the clock that counts use, and the screen it raises.
//!
//! Its cards and settings are in `ui-breaks`, which Settings' Breaks tab draws too.

mod clock;
mod idle;
mod screen;

use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

use rune::{El, Tx};
use ui_base::{App, Cover, Part, Place};
use ui_breaks::BreakSettings;

use clock::Counter;
use screen::Screen;

pub struct Breaks;

#[derive(Default)]
struct State {
    counter: Counter,
    screen: Option<Screen>,
}

impl Part for Breaks {
    fn id(&self) -> &'static str {
        "breaks"
    }

    fn frame(&self, clock: f64, app: &mut App, tx: &mut Tx) -> bool {
        let mut counter = std::mem::take(&mut app.part_mut::<State>().counter);
        let up = counter.tick(clock, app, tx);
        app.part_mut::<State>().counter = counter;
        if up && !ui_breaks::is_due(app) {
            ui_breaks::set_due(app, true);
            raise(tx);
        }
        ui_breaks::frame(clock, app, tx);
        follow(clock, app, tx)
    }

    fn cover(&self, app: &App) -> Option<Cover> {
        app.part::<State>()?.screen.as_ref().map(|_| Cover::Veil)
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        if matches!(place, Place::Cover)
            && let Some(screen) = &app.part::<State>()?.screen
        {
            screen::draw(screen, app);
        }
        None
    }
}

/// Opens, moves or shuts the screen as the break is due or not.
fn follow(clock: f64, app: &mut App, tx: &mut Tx) -> bool {
    if !ui_breaks::is_due(app) {
        return app.part_mut::<State>().screen.take().is_some();
    }
    let now = tx.unix_ms();
    let still = app.window.get().reduced_motion;
    let settings = BreakSettings::read(app);
    let screen = &mut app.part_mut::<State>().screen;
    let opened = screen.is_none();
    let screen = screen.get_or_insert_with(|| Screen::open(&settings, clock, now, RandomState::new().hash_one(())));
    let (redraw, next) = screen.step(clock, now, still);
    // Nothing moves where nobody can see it; the window coming back draws a frame.
    if let Some(next) = next.filter(|_| tx.window_visible()) {
        tx.wake_after(Duration::from_secs_f64(next));
    }
    opened || redraw
}

/// Brings the window forward so a break due while the reader is in another app
/// is seen, not drawn behind it.
fn raise(tx: &mut Tx) {
    let window = tx.window_key().unwrap_or("main").to_string();
    tx.focus_window(window);
}

/// The break is over: the count starts again.
fn done(app: &mut App) {
    app.part_mut::<State>().counter.restart();
    ui_breaks::set_due(app, false);
}

#[cfg(test)]
mod tests {
    use rune::{Key, KeyEvent, Mods};
    use ui_base::{Action, Page, Shortcut, offscreen, pressed};

    use super::*;

    /// Something under the break with a shortcut of its own.
    struct Shell;
    impl Part for Shell {
        fn id(&self) -> &'static str {
            "shell"
        }
        fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
            let opens = pressed(app, Shortcut::IssuesOpen, key, tx);
            if opens {
                app.act(Action::Go(Page::Issues), tx);
            }
            opens
        }
    }

    #[test]
    fn a_break_holds_the_apps_shortcuts_back_but_for_the_app_wide_ones() {
        let mut rt = offscreen(App::with_parts(&[&Shell, &Breaks]));
        rt.frame(0.0);
        let press = |rt: &mut rune::Runtime<App>, key, alt| {
            let mods = Mods {
                ctrl: !cfg!(target_os = "macos"),
                alt,
                ..Mods::CMD
            };
            rt.key(KeyEvent {
                key: Key::Command(key),
                mods,
            });
            rt.frame(0.1);
        };
        rt.update(|app, _| ui_breaks::set_due(app, true));
        rt.frame(0.1);
        rt.frame(0.1);
        assert!(rt.find("break/back").is_some());
        let before = rt.state.look().palette;
        press(&mut rt, 'i', false);
        assert!(rt.state.nav.page != Page::Issues);
        press(&mut rt, 't', true);
        assert!(rt.state.look().palette != before);

        rt.update(|app, _| done(app));
        rt.frame(0.1);
        press(&mut rt, 'i', false);
        assert!(rt.state.nav.page == Page::Issues);
    }
}
