//! The dock badge, and the urgency hint that is Linux's nearest to it
//! (`useDockBadge.ts`).

use rune::Taskbar;
use ui_base::App;

use crate::State;

/// Mirrors the count of sessions wanting the reader onto the dock icon.
///
/// Nothing here has to clear it: viewing a row reads its completion, answering
/// a request retires the ask, and the count falls to zero as the rail empties.
pub fn count(app: &mut App) {
    let now = app.store.attention();
    let state = app.part_mut::<State>();
    let was = state.attention;
    // Before the first frame there is nothing to mark; the next tick is after it.
    let Some(window) = state.window.get().filter(|_| now != was) else {
        return;
    };
    // Tauri has no badge on Windows, so neither has the React app.
    if cfg!(not(windows)) {
        window.set_taskbar(Taskbar::new().badge(now as u32, format!("{now}")));
    }
    state.attention = now;
    if cfg!(target_os = "linux")
        && let Some(on) = hint(was, now, app.window.get().focused)
    {
        urgent(app, on);
    }
}

/// What a move of the count does to the hint. Raised only by a rise while the
/// reader is away: a taskbar entry flashing at someone looking at the window
/// says nothing.
fn hint(was: usize, now: usize, focused: bool) -> Option<bool> {
    match now {
        0 => Some(false),
        _ => (now > was && !focused).then_some(true),
    }
}

/// `set_window_urgent`: the taskbar or dock highlights the window until it is
/// cleared. Nothing elsewhere than Linux.
pub fn urgent(app: &mut App, on: bool) {
    if cfg!(not(target_os = "linux")) || on && gnome(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()) {
        return;
    }
    if let Some(window) = app.part_mut::<State>().window.get() {
        window.flash(on);
    }
}

/// GNOME answers an urgent window with a "Dray is ready" banner of its own, a
/// second one for an event that already posted one.
fn gnome(desktop: &str) -> bool {
    desktop.split(':').any(|d| d.eq_ignore_ascii_case("gnome"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_rise_while_away_is_urgent() {
        assert_eq!(hint(0, 1, false), Some(true));
        assert_eq!(hint(1, 2, false), Some(true));
        assert_eq!(hint(0, 1, true), None, "they are looking at it");
        assert_eq!(hint(2, 1, false), None);
        assert_eq!(hint(1, 0, false), Some(false));
        assert_eq!(hint(1, 0, true), Some(false));
    }

    #[test]
    fn gnome_is_one_of_the_names_a_desktop_goes_by() {
        assert!(gnome("GNOME") && gnome("ubuntu:GNOME"));
        assert!(!gnome("KDE") && !gnome(""));
    }
}
