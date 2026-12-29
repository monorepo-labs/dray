//! Dray Island's picks. The switch and the key are Dray's to keep, and handed to
//! the island at every launch; the rest are the island's own preferences, which
//! its right-click menu writes too, so they are read back from it. Every row
//! works while the island is off, so it opens the way the reader left it.

pub mod capture;
mod pictures;
mod recorder;
mod tab;

use std::collections::HashMap;
use std::time::Duration;

pub use recorder::take as record_key;
pub use tab::{chevron, draw};
use ui_base::{App, Value, error_text, json};

use crate::Os;

/// The modifier tapped alone to open the island, and again to dictate.
const KEY: &str = "ade.islandKey";
const ENABLED: &str = "ade.islandEnabled";

/// How often the island is asked what its own menu changed.
const REREAD: Duration = Duration::from_secs(3);

/// What the island last said of its preferences. Labs' switches are among them.
#[derive(Default)]
pub struct Island {
    pub prefs: HashMap<String, String>,
    saves: u64,
    /// Which save each was last changed by.
    saved: HashMap<String, u64>,
    /// The page is on screen, and the window is behind another.
    open: bool,
    away: bool,
    /// Moves with every reread and departure, which ends the rereading before.
    visit: u64,
    pub recording: bool,
    pub refused: Option<&'static str>,
}

/// One of the island's own preferences.
pub fn pref<'a>(app: &'a App, name: &str) -> Option<&'a str> {
    app.part::<Island>()?.prefs.get(name).map(String::as_str)
}

/// Changes one here alone, for a command that changes the island's as well.
pub fn keep(app: &mut App, name: &str, value: &str) {
    let my = app.part_mut::<Island>();
    my.saves += 1;
    my.saved.insert(name.into(), my.saves);
    my.prefs.insert(name.into(), value.into());
}

/// Writes one of them, here at once and to the island.
pub fn save(app: &mut App, name: &str, value: &str) {
    keep(app, name, value);
    tell(app, "set_island_pref", json!({ "name": name, "value": value }));
}

/// Sends the island something. One that will not take it is logged, never shown.
pub fn tell(app: &mut App, cmd: &'static str, args: Value) {
    app.call(cmd, args, move |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("[island] {cmd}: {}", error_text(&e));
        }
    });
}

/// Reads them all. One saved since the asking keeps what it was saved as.
pub fn read(app: &mut App) {
    let at = app.part_mut::<Island>().saves;
    app.call("island_prefs", json!({}), move |app, reply, _| {
        let Some(read) = reply.ok().and_then(|r| serde_json::from_value::<HashMap<_, _>>(r).ok()) else {
            return;
        };
        app.part_mut::<Island>().take(read, at);
    });
}

impl Island {
    /// Takes an answer asked for when `at` saves had been made.
    fn take(&mut self, read: HashMap<String, String>, at: u64) {
        let old = std::mem::replace(&mut self.prefs, read);
        let newer = old
            .into_iter()
            .filter(|(name, _)| self.saved.get(name).is_some_and(|&s| s > at));
        self.prefs.extend(newer);
    }
}

/// The page came on screen: reads now, and every few seconds while the window is
/// in front, since a pick made in the island's own menu moves no focus here.
pub fn arrive(app: &mut App) {
    let my = app.part_mut::<Island>();
    my.open = true;
    let away = my.away;
    read(app);
    if !away {
        reread(app);
    }
}

fn reread(app: &mut App) {
    let my = app.part_mut::<Island>();
    my.visit += 1;
    let visit = my.visit;
    app.after(REREAD, move |app, _| {
        if app.part_mut::<Island>().visit == visit {
            read(app);
            reread(app);
        }
    });
}

/// The window came to the front, or left it.
pub fn window_focus(app: &mut App, focused: bool) {
    let my = app.part_mut::<Island>();
    my.away = !focused;
    my.visit += 1;
    if focused && my.open {
        read(app);
        reread(app);
    }
}

/// The page left.
pub fn leave(app: &mut App) {
    let my = app.part_mut::<Island>();
    my.open = false;
    my.visit += 1;
    my.recording = false;
    my.refused = None;
}

/// The reader's key, by the name that travels to every island. Until one is
/// picked here it is the one the island has, as at launch.
fn key(app: &App) -> &str {
    let picked = app.prefs.str(KEY).or_else(|| pref(app, "island.key"));
    picked.unwrap_or("control")
}

/// The reader's switch, on until they turn it off.
fn enabled(app: &App) -> bool {
    app.prefs.bool(ENABLED).unwrap_or(true)
}

/// Hands the key to the island and starts or stops it to match the switch. The
/// desktop part does the same at launch.
fn apply(app: &mut App) {
    let key = if enabled(app) { key(app) } else { "off" };
    let args = json!({ "key": key });
    tell(app, "configure_island", args);
}

fn set_enabled(app: &mut App, on: bool) {
    app.prefs.set(ENABLED, on);
    apply(app);
}

fn set_key(app: &mut App, key: &str) {
    app.prefs.set(KEY, key);
    apply(app);
}

/// The keys to pick from. The Mac's names travel to every island; Linux and
/// Windows read Option as Alt and Command as Super or Win, and their keyboards
/// print those.
fn keys(os: Os) -> [(&'static str, &'static str); 3] {
    match os {
        Os::Mac => [
            ("control", "⌃ Control"),
            ("option", "⌥ Option"),
            ("command", "⌘ Command"),
        ],
        Os::Windows => [("control", "Ctrl"), ("option", "Alt"), ("command", "Win")],
        Os::Linux => [("control", "Ctrl"), ("option", "Alt"), ("command", "Super")],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_the_islands_own_until_one_is_picked_here() {
        let mut app = App::bare();
        assert_eq!(key(&app), "control");
        app.answers(&[
            ("island_prefs", json!({ "island.key": "option" })),
            ("configure_island", json!(null)),
        ]);
        read(&mut app);
        assert_eq!(key(&app), "option");
        set_key(&mut app, "command");
        assert_eq!(key(&app), "command");
    }

    #[test]
    fn a_read_older_than_a_save_undoes_only_what_was_not_saved() {
        let said =
            |tap: &str, hold: &str| HashMap::from([("tap", tap), ("hold", hold)].map(|(k, v)| (k.into(), v.into())));
        let mut app = App::bare();
        app.part_mut::<Island>().take(said("single", "off"), 0);
        keep(&mut app, "tap", "double");
        app.part_mut::<Island>().take(said("single", "on"), 0);
        assert_eq!((pref(&app, "tap"), pref(&app, "hold")), (Some("double"), Some("on")));
        app.part_mut::<Island>().take(said("single", "on"), 1);
        assert_eq!(pref(&app, "tap"), Some("single"));
    }

    #[test]
    fn an_answer_that_is_no_list_changes_nothing() {
        let mut app = App::bare();
        app.answers(&[("island_prefs", json!("nonsense"))]);
        keep(&mut app, "tap", "double");
        read(&mut app);
        assert_eq!(pref(&app, "tap"), Some("double"));
    }

    #[test]
    fn the_switch_and_the_key_are_kept() {
        let mut app = App::bare();
        assert_eq!((enabled(&app), key(&app)), (true, "control"));
        set_key(&mut app, "option");
        set_enabled(&mut app, false);
        assert_eq!((enabled(&app), key(&app)), (false, "option"));
    }
}
