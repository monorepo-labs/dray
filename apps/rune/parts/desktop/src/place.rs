//! Where the window was and how big, over a restart, as Tauri's window-state
//! plugin keeps it.

use rune::{App as Host, Display, Tx, WindowPlacement};
use serde::{Deserialize, Serialize};
use ui_base::App;

use crate::State;

const KEY: &str = "window";
/// A Mac places windows in points, one space over displays of any scale.
const IN_POINTS: bool = cfg!(target_os = "macos");
/// How much of a window's top edge has to show, in points, for it to be put
/// back there: as wide, and half as tall. Rune's own rule for a frame it keeps.
const STRIP: (f64, f64) = (64.0, 32.0);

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
    /// How big to make it once its display has said at what scale.
    #[serde(skip)]
    owed_size: Option<(u32, u32)>,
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

    /// A frame carried over from the Tauri app, whose file has no scale. Where
    /// windows are placed in points it can't be asked for before this one is up.
    fn unscaled(&self) -> bool {
        self.scale == 0.0 && self.width > 0 && self.height > 0 && !self.maximized && !self.fullscreen
    }

    /// Makes the window the size it is owed, once.
    fn resize(&mut self, scale: f64, tx: &mut Tx) {
        if let Some((w, h)) = self.owed_size.take() {
            tx.resize_window_instant(((f64::from(w) / scale) as f32, (f64::from(h) / scale) as f32));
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
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let in_points = IN_POINTS || wayland;
    let unscaled = saved.filter(|p| in_points && p.unscaled());
    app.part_mut::<State>().place = Placed {
        owed: saved
            .filter(|p| cfg!(target_os = "linux") && !p.maximized && !p.fullscreen)
            .or(unscaled)
            .map(|p| (p.x, p.y)),
        owed_size: unscaled.map(|p| (p.width, p.height)),
        ..saved.unwrap_or_default()
    };
    let host = host.on_placement(|app, now, tx| {
        let place = &mut app.part_mut::<State>().place;
        let owed = place.owed.take().filter(|at| *at != now.position);
        let shown = owed.and_then(|at| {
            let size = place.owed_size.unwrap_or(now.content_size);
            scale_there(at, size, &rune::displays()).map(|scale| (at, scale))
        });
        place.resize(shown.filter(|_| IN_POINTS).map_or(now.scale, |(_, scale)| scale), tx);
        place.moved(&now);
        if let (Some(((x, y), scale)), Some(handle)) = (shown, app.handle()) {
            // Points are one space over every Mac display, so they are read off
            // the one the frame was on. X11 turns them back at the window's own scale.
            let scale = if IN_POINTS { scale } else { now.scale };
            handle.set_logical_position((f64::from(x) / scale, f64::from(y) / scale));
        }
        false
    });
    if unscaled.is_some() {
        if !wayland {
            return host;
        }
        // Which never tells of a placement, but does of the display it is on.
        return host.on_window_geometry(|app, now, tx| {
            if now.has_output {
                app.part_mut::<State>().place.resize(now.scale_factor, tx);
            }
            false
        });
    }
    match Placed::opens(saved, cfg!(target_os = "macos")) {
        Opens::New => host,
        Opens::FullScreen => host.centered().full_screen(true),
        Opens::At(placement) => host.window_placement(placement),
    }
}

/// The scale of the display a frame in physical pixels has its top edge on,
/// enough of it to drag. None where every display that had it is gone, and the
/// window stays where the system opened it.
fn scale_there((x, y): (i32, i32), (width, _): (u32, u32), displays: &[Display]) -> Option<f64> {
    let overlap = |a: i32, long: f64, b: i32, side: u32| {
        (f64::from(a) + long).min(f64::from(b) + f64::from(side)) - f64::from(a).max(f64::from(b))
    };
    let shown = |d: &Display| {
        let strip = (f64::from(width), STRIP.1 * d.scale);
        let across = overlap(x, strip.0, d.position.0, d.size.0);
        let down = overlap(y, strip.1, d.position.1, d.size.1);
        let enough = across >= strip.0.min(STRIP.0 * d.scale) && down >= strip.1 / 2.0;
        enough.then_some(across * down)
    };
    let mut most = None;
    for d in displays {
        if let Some(area) = shown(d).filter(|area| most.is_none_or(|(held, _)| *area > held)) {
            most = Some((area, d.scale));
        }
    }
    most.map(|(_, scale)| scale)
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

    fn display(position: (i32, i32), size: (u32, u32), scale: f64) -> Display {
        Display {
            id: None,
            name: None,
            position,
            size,
            scale,
            primary: position == (0, 0),
        }
    }

    /// An ordinary monitor over a MacBook's own Retina screen: 1080 points down,
    /// so 2160 of its pixels, which is far below the monitor it would open on.
    #[test]
    fn a_frame_is_read_at_the_scale_of_the_display_it_was_on() {
        let two = [
            display((0, 0), (1920, 1080), 1.0),
            display((0, 2160), (3024, 1964), 2.0),
        ];
        assert_eq!(scale_there((400, 2300), (2400, 1600), &two), Some(2.0));
        assert_eq!(scale_there((100, 40), (1200, 800), &two), Some(1.0));
    }

    #[test]
    fn a_frame_off_every_display_is_left_to_the_system() {
        let one = [display((0, 0), (3024, 1964), 2.0)];
        assert_eq!(scale_there((400, 2300), (2400, 1600), &one), None);
        // A sliver of the top edge is nothing to drag it back by.
        assert_eq!(scale_there((400, 1944), (2400, 1600), &one), None);
        assert_eq!(scale_there((-2300, 40), (2400, 1600), &one), None);
        assert_eq!(scale_there((400, 40), (2400, 1600), &[]), None);
    }

    #[test]
    fn a_frame_half_off_the_side_goes_back_as_it_was() {
        let one = [display((0, 0), (3024, 1964), 2.0)];
        assert_eq!(scale_there((-1200, 40), (2400, 1600), &one), Some(2.0));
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

    /// The Tauri app's file never says at what scale its pixels were.
    #[test]
    fn a_frame_carried_over_has_no_scale_until_it_is_kept_here() {
        let mut placed: Placed = serde_json::from_value(serde_json::json!({
            "x": 100, "y": 40, "width": 2200, "height": 1480, "maximized": false, "fullscreen": false,
        }))
        .unwrap();
        assert!(placed.unscaled());
        placed.moved(&at(100, 1200));
        assert!(!placed.unscaled());
        assert!(!Placed::default().unscaled());
    }

    #[test]
    fn elsewhere_the_first_window_is_an_ordinary_one() {
        assert_eq!(Placed::opens(None, false), Opens::New);
        assert_eq!(Placed::opens(Some(Placed::default()), false), Opens::New);
    }
}
