//! Where the window was and how big, over a restart, as Tauri's window-state
//! plugin keeps it.

use rune::{App as Host, WindowPlacement};
use serde::{Deserialize, Serialize};
use ui_base::App;

use crate::State;

const KEY: &str = "window";

/// The window's own frame, in physical pixels, and what it was made of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placed {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
    maximized: bool,
    fullscreen: bool,
    /// Where to put the window once it is up. An X11 window manager centres a
    /// new one whatever place it asks for, and moves it after without a word.
    #[serde(skip)]
    owed: Option<(i32, i32)>,
}

/// How the window opens.
#[derive(Debug, PartialEq)]
enum Opens {
    /// Where the system puts a new one, at the size it is made.
    New,
    FullScreen,
    At(WindowPlacement),
}

impl Placed {
    /// What it filled or shrank from is kept, so that is what it goes back to.
    fn moved(&mut self, now: &WindowPlacement) {
        self.maximized = now.maximized;
        self.fullscreen = now.full_screen;
        let own = !now.maximized && !now.minimized && !now.full_screen;
        if own && now.content_size.0 > 0 && now.content_size.1 > 0 {
            (self.x, self.y) = now.position;
            (self.width, self.height) = now.content_size;
            self.scale = now.scale;
        }
    }

    /// A Mac's very first window is full screen, and so is the one after
    /// quitting in it. Behind that is the made size, centred, not the frame it had.
    fn opens(saved: Option<Placed>, mac: bool) -> Opens {
        match saved {
            None if mac => Opens::FullScreen,
            Some(saved) if mac && saved.fullscreen => Opens::FullScreen,
            Some(saved) if saved.width > 0 && saved.height > 0 => Opens::At(WindowPlacement {
                position: (saved.x, saved.y),
                content_size: (saved.width, saved.height),
                scale: saved.scale,
                maximized: saved.maximized,
                full_screen: saved.fullscreen,
                ..WindowPlacement::default()
            }),
            _ => Opens::New,
        }
    }
}

/// Opens the window as it was left, and hears where it goes from there.
pub fn restore(host: Host<App>, app: &mut App) -> Host<App> {
    let saved: Option<Placed> = app.prefs.get(KEY).and_then(|v| serde_json::from_value(v.clone()).ok());
    app.part_mut::<State>().place = Placed {
        owed: saved
            .filter(|p| cfg!(target_os = "linux") && !p.maximized && !p.fullscreen)
            .map(|p| (p.x, p.y)),
        ..saved.unwrap_or_default()
    };
    let host = host.on_placement(|app, now, _| {
        let place = &mut app.part_mut::<State>().place;
        let owed = place.owed.take().filter(|at| *at != now.position && on_a_display(*at));
        place.moved(&now);
        if let (Some((x, y)), Some(handle)) = (owed, app.handle()) {
            handle.set_logical_position((f64::from(x) / now.scale, f64::from(y) / now.scale));
        }
        false
    });
    match Placed::opens(saved, cfg!(target_os = "macos")) {
        Opens::New => host,
        Opens::FullScreen => host.centered().full_screen(true),
        Opens::At(placement) => host.window_placement(placement),
    }
}

/// Whether the monitor that was there still is.
fn on_a_display((x, y): (i32, i32)) -> bool {
    rune::displays().iter().any(|d| {
        let across = d.position.0..d.position.0 + d.size.0 as i32;
        let down = d.position.1..d.position.1 + d.size.1 as i32;
        across.contains(&x) && down.contains(&y)
    })
}

/// Kept as the app quits.
pub fn save(app: &mut App) {
    let facts = app.window.get();
    let mut placed = app.part_mut::<State>().place;
    // Wayland never says where a window is, so its size is read off the view.
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && !facts.maximized && !facts.full_screen {
        (placed.width, placed.height) = (facts.size.0 as u32, facts.size.1 as u32);
        placed.scale = 1.0;
    }
    placed.maximized = facts.maximized;
    placed.fullscreen = facts.full_screen;
    if let Ok(value) = serde_json::to_value(placed) {
        app.prefs.set(KEY, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, width: u32) -> WindowPlacement {
        WindowPlacement {
            position: (x, 40),
            content_size: (width, 800),
            scale: 2.0,
            ..WindowPlacement::default()
        }
    }

    #[test]
    fn a_reload_keeps_the_windows_place() {
        use ui_base::Part;
        let start = || App::with_parts(&[&crate::Desktop]);
        let (mut before, mut app) = (start(), start());
        let state = before.part_mut::<State>();
        (state.place.width, state.attention, state.quit_asked) = (900, 2, true);
        let window = state.window.clone();
        crate::Desktop.reloaded(&mut before, &mut app);
        let now = app.part_mut::<State>();
        assert!(std::rc::Rc::ptr_eq(&now.window, &window));
        assert_eq!((now.place.width, now.attention, now.quit_asked), (900, 2, false));
    }

    #[test]
    fn a_maximized_window_keeps_the_frame_it_grew_from() {
        let mut placed = Placed::default();
        placed.moved(&at(100, 1200));
        placed.moved(&WindowPlacement {
            maximized: true,
            ..at(0, 1920)
        });
        assert_eq!((placed.x, placed.width, placed.maximized), (100, 1200, true));
        let Opens::At(next) = Placed::opens(Some(placed), false) else {
            panic!("it was placed")
        };
        assert_eq!((next.position, next.content_size.0), ((100, 40), 1200));
        assert!(next.maximized);
    }

    #[test]
    fn it_is_kept_as_the_app_quits() {
        let mut app = App::bare();
        ui_base::Part::quit(&crate::Desktop, &mut app);
        assert!(app.prefs.get(KEY).is_some());
    }

    #[test]
    fn a_minimized_one_does_too_and_opens_on_screen() {
        let mut placed = Placed::default();
        placed.moved(&at(100, 1200));
        placed.moved(&WindowPlacement {
            minimized: true,
            ..at(-32000, 160)
        });
        assert_eq!((placed.x, placed.width, placed.maximized), (100, 1200, false));
    }

    #[test]
    fn a_mac_opens_full_screen_first_and_after_quitting_in_it() {
        let mut placed = Placed::default();
        placed.moved(&at(100, 1200));
        assert!(matches!(Placed::opens(Some(placed), true), Opens::At(_)));
        placed.fullscreen = true;
        assert_eq!(Placed::opens(Some(placed), true), Opens::FullScreen);
        assert_eq!(Placed::opens(None, true), Opens::FullScreen);
    }

    #[test]
    fn elsewhere_the_first_window_is_an_ordinary_one() {
        assert_eq!(Placed::opens(None, false), Opens::New);
        assert_eq!(Placed::opens(Some(Placed::default()), false), Opens::New);
    }
}
