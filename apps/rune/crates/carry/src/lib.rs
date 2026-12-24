//! A reader who moves here from today's app finds their settings as they left
//! them.
//!
//! That app keeps them in its web view's `localStorage` ([`stores`]) and the
//! window's place in a file of its own ([`place`]). They come over once, on the
//! first launch, each in the form this app keeps it ([`forms`]). Nothing of the
//! other app's is written to: the reader may go back, and it may be running.

mod forms;
mod place;
mod stores;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use ui_base::Prefs;

/// Tauri's name for the app, which its files and every engine's go under.
const APP_ID: &str = "com.yogesh.dray";
/// How far this has got, as [`Got`] has it.
const MARK: &str = "dray.carried";
/// The home folder a debug build carries from. Without it, it carries nothing:
/// it is no reader's own, and the release app on the same machine has settings.
const FROM: &str = "DRAY_CARRY_FROM";

/// Settings that say one thing between them, so where this app holds any of a
/// row, none of it is brought over.
const TOGETHER: [&[&str]; 3] = [
    &[
        "dray.onboarded",
        "dray.signedIn",
        "dray.onboardingBot",
        "dray.signInSkipped",
    ],
    &[
        "ade.starredModelsByHarness",
        "ade.starredModels",
        "ade.fxStarsSeeded",
        "ade.offeredModels",
    ],
    &["dray.boatPicks", "dray.sandboxPicks", "dray.cloudPicks"],
];

/// Work the other app has in hand, and picks up again itself while it runs.
const IN_HAND: [&str; 2] = ["dray.botMoves", "ade.boatHeld"];

/// What [`MARK`] says. Nothing at all is a first launch.
#[derive(Clone, Copy, PartialEq)]
enum Got {
    /// The settings could not be read, so one more launch tries.
    Nothing,
    /// The settings, but not [`IN_HAND`], which the other app was open on.
    Settings,
    /// All there is, or there was nothing.
    All,
}

impl Got {
    const NAMES: [(Got, &str); 3] = [(Got::Nothing, "none"), (Got::Settings, "settings"), (Got::All, "all")];

    fn read(prefs: &Prefs) -> Option<Got> {
        let mark = prefs.get(MARK)?.as_str();
        let known = Got::NAMES.into_iter().find(|(_, name)| Some(*name) == mark);
        Some(known.map_or(Got::All, |(got, _)| got))
    }

    fn name(self) -> String {
        let (_, name) = Got::NAMES
            .into_iter()
            .find(|(got, _)| *got == self)
            .expect("each has one");
        name.into()
    }
}

/// Brings the settings over, once. Before anything has read a preference: the
/// palette, shortcuts, projects and machines are read as the app is made.
pub fn over(prefs: &mut Prefs) {
    let debug = cfg!(debug_assertions);
    let from = std::env::var_os(FROM).filter(|from| debug && !from.is_empty());
    match (from.map(PathBuf::from), std::env::home_dir()) {
        (Some(home), _) => carry(prefs, &stores::Places::under(&home), &[home.join(".dray")]),
        (None, Some(home)) if !debug => {
            let homes = [ui_base::home(), home.join(".dray")];
            carry(prefs, &stores::Places::of(&home), &homes);
        }
        _ => {}
    }
}

/// `homes` are the Dray homes the other app may be open on.
fn carry(prefs: &mut Prefs, places: &stores::Places, homes: &[PathBuf]) {
    let got = Got::read(prefs);
    let running = || homes.iter().any(|home| is_open(home));
    if got == Some(Got::All) || (got == Some(Got::Settings) && running()) {
        return;
    }
    let mut found = match found(places) {
        Ok(found) => found,
        Err(e) => {
            log::warn!("no settings carried over: {e}");
            // Marked as taken in, so this reader is not told they are new.
            let next = if got.is_none() { Got::Nothing } else { Got::All };
            prefs.take_in([(MARK.to_string(), next.name().into())]);
            prefs.set(MARK, next.name());
            return;
        }
    };
    let in_hand = |key: &String| IN_HAND.contains(&key.as_str());
    let mut now = Got::All;
    if got == Some(Got::Settings) {
        found.retain(|key, _| in_hand(key));
    } else if running() && found.keys().any(in_hand) {
        found.retain(|key, _| !in_hand(key));
        now = Got::Settings;
    }
    take(prefs, found);
    prefs.set(MARK, now.name());
}

/// What the other app kept, in this one's form.
fn found(places: &stores::Places) -> Result<Map<String, Value>, stores::Error> {
    let Some(kept) = stores::read(places)? else {
        return Ok(Map::new());
    };
    let mut found = converted(kept);
    if let Some(window) = place::read(&places.config) {
        found.insert(place::KEY.into(), window);
    }
    Ok(found)
}

fn converted(kept: BTreeMap<String, String>) -> Map<String, Value> {
    let read = |(key, text): (String, String)| forms::read(&key, &text).map(|value| (key, value));
    kept.into_iter().filter_map(read).collect()
}

fn take(prefs: &mut Prefs, mut found: Map<String, Value>) {
    for row in TOGETHER {
        if row.iter().any(|key| prefs.get(key).is_some()) {
            row.iter().for_each(|key| drop(found.remove(*key)));
        }
    }
    prefs.take_in(found);
}

/// Whether the other app is open on `home`: it holds this lock for as long as it is.
fn is_open(home: &Path) -> bool {
    let lock = File::open(home.join("app.lock"));
    lock.is_ok_and(|lock| matches!(lock.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)))
}
