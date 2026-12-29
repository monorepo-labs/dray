//! The list's width while it is dragged (`lib/resize.ts`), for the one pane
//! here. Shell's shared handle takes this over once it has one.

use ui_base::App;

const DEFAULT: f32 = 288.0;
const MIN: f32 = 180.0;
/// The narrowest the file beside the list may get.
const VIEWER_MIN: f32 = 360.0;
/// How far one arrow press moves the edge.
pub const STEP: f32 = 16.0;

/// How near the default a stored width has to land to stick there.
const SNAP: f32 = 12.0;
/// How far a drag pulls from the default before the edge lets go of it.
const DETENT: f32 = 40.0;
/// The most the edge stretches while the default holds it.
const GIVE: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pull {
    Rest,
    Drag,
    Release,
    /// The detent has let go, which it does once a drag.
    Follow,
}

/// A drag of the edge: where it began, and the pointer's own width since.
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    pub start: f32,
    pub raw: Option<f32>,
    /// The width last drawn, which says whether the detent has just let go.
    last: f32,
    free: bool,
}

impl Drag {
    pub fn new(start: f32) -> Drag {
        Drag {
            start,
            raw: None,
            last: start,
            free: false,
        }
    }

    pub fn to(&mut self, raw: f32, bounds: (f32, f32)) {
        self.raw = Some(raw);
        let now = snap(raw, bounds, self.pull());
        self.free |= held(self.last, bounds) && !held(now, bounds);
        self.last = now;
    }

    pub fn pull(&self) -> Pull {
        if self.free { Pull::Follow } else { Pull::Drag }
    }

    /// What a release leaves the list at.
    pub fn end(&self, bounds: (f32, f32)) -> Option<f32> {
        let pull = if self.free { Pull::Rest } else { Pull::Release };
        // A press that never moved is not a drag, and must not write a width.
        self.raw.map(|raw| snap(raw, bounds, pull))
    }
}

/// The least and the most the list may take of `viewport`.
pub fn bounds(viewport: f32, taken: f32) -> (f32, f32) {
    let cap = (viewport - taken - VIEWER_MIN).max(0.0);
    (MIN.min(cap), cap)
}

pub fn snap(raw: f32, (min, max): (f32, f32), pull: Pull) -> f32 {
    let within = |n: f32| n.min(max).max(min);
    let (clamped, target) = (within(raw), within(DEFAULT));
    let off = raw - target;
    match pull {
        Pull::Follow => clamped,
        Pull::Rest if (clamped - target).abs() < SNAP => target,
        Pull::Rest => clamped,
        _ if off.abs() >= DETENT => clamped,
        Pull::Drag => within((target + GIVE * (1.5 * off / DETENT).tanh()).round()),
        Pull::Release => target,
    }
}

/// Whether the detent holds a list this wide.
fn held(width: f32, bounds: (f32, f32)) -> bool {
    (width - snap(DEFAULT, bounds, Pull::Rest)).abs() <= GIVE
}

/// What the window leaves for the list, by the panes either side of the chat.
pub fn room(app: &App) -> (f32, f32) {
    let panel = || {
        let own = app.nav.session.as_deref();
        let own = own.and_then(|id| app.prefs.f32(&format!("ade.rightPanelWidth.{id}")));
        own.unwrap_or(512.0)
    };
    let panel = app.nav.panel.map_or(0.0, |_| panel());
    bounds(app.window.get().size.0, app.sidebar_width().unwrap_or(0.0) + panel)
}

/// The width the reader last left the list at.
pub fn stored(app: &App) -> f32 {
    app.prefs.f32("ade.filesListWidth").unwrap_or(DEFAULT)
}

/// The default, as far as the window allows it.
pub fn home(app: &App) -> f32 {
    snap(DEFAULT, room(app), Pull::Rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: (f32, f32) = (180.0, 900.0);

    #[test]
    fn the_viewer_keeps_its_floor_over_the_lists_own() {
        assert_eq!(bounds(1200.0, 240.0), (180.0, 600.0));
        assert_eq!(bounds(700.0, 240.0), (100.0, 100.0));
        assert_eq!(bounds(500.0, 240.0), (0.0, 0.0));
    }

    #[test]
    fn a_stored_width_near_the_default_is_the_default() {
        assert_eq!(snap(280.0, WIDE, Pull::Rest), 288.0);
        assert_eq!(snap(300.0, WIDE, Pull::Rest), 300.0);
        assert_eq!(snap(20.0, WIDE, Pull::Rest), 180.0);
        assert_eq!(snap(2000.0, WIDE, Pull::Rest), 900.0);
    }

    #[test]
    fn a_drag_stretches_and_then_lets_go() {
        let pulled = snap(310.0, WIDE, Pull::Drag);
        assert!(pulled > 288.0 && pulled <= 298.0 && held(pulled, WIDE));
        assert_eq!(snap(330.0, WIDE, Pull::Drag), 330.0);
        assert_eq!(snap(310.0, WIDE, Pull::Release), 288.0);
        assert_eq!(snap(310.0, WIDE, Pull::Follow), 310.0);
    }

    #[test]
    fn the_detent_lets_go_once_a_drag_from_either_side() {
        let mut drag = Drag::new(400.0);
        drag.to(300.0, WIDE);
        assert_eq!(drag.pull(), Pull::Drag);
        drag.to(230.0, WIDE);
        assert_eq!(drag.pull(), Pull::Follow);
        drag.to(270.0, WIDE);
        assert_eq!(drag.end(WIDE), Some(270.0));
        assert_eq!(Drag::new(300.0).end(WIDE), None);
    }

    #[test]
    fn a_window_too_narrow_for_the_default_holds_what_it_can() {
        assert_eq!(snap(240.0, (180.0, 240.0), Pull::Rest), 240.0);
        assert_eq!(snap(200.0, (180.0, 240.0), Pull::Release), 200.0);
    }
}
