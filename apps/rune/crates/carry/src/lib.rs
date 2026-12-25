//! A reader who moves here from today's app finds their settings as they left
//! them.
//!
//! That app keeps them in its web view's `localStorage` ([`stores`]) and the
//! window's place in a file of its own ([`place`]). They come over once, on the
//! first launch, each in the form this app keeps it ([`forms`]). Nothing of the
//! other app's is written to: the reader may go back, and it may be running.
//!
//! But for one word, as the reader does go back ([`back_on_stable`]).

mod back;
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

/// Where that app keeps which updates its reader takes.
const CHANNEL: &str = "ade.updateChannel";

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
    /// The settings could not be read twice, and nothing tries again. Apart from
    /// [`Got::All`] so that a later version that can read them knows who is owed.
    Missed,
}

impl Got {
    const NAMES: [(Got, &str); 4] = [
        (Got::Nothing, "none"),
        (Got::Settings, "settings"),
        (Got::All, "all"),
        (Got::Missed, "missed"),
    ];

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

/// Tells the other app its reader is on Stable, just before it takes this one's
/// place. It last heard Beta, and would offer this app again at once. `home` is
/// the Dray home it would be open on, where it keeps its settings to itself.
pub fn back_on_stable(home: &Path) -> Result<(), stores::Error> {
    if cfg!(debug_assertions) {
        return Err("a debug build writes to no other app's settings".into());
    }
    let reader = std::env::home_dir().ok_or("no home folder")?;
    if [home, &reader.join(".dray")].into_iter().any(is_open) {
        return Err("the other app is open".into());
    }
    back::say(&stores::Places::of(&reader), CHANNEL, "\"stable\"")
}

/// `homes` are the Dray homes the other app may be open on.
fn carry(prefs: &mut Prefs, places: &stores::Places, homes: &[PathBuf]) {
    let got = Got::read(prefs);
    let running = || homes.iter().any(|home| is_open(home));
    if matches!(got, Some(Got::All | Got::Missed)) || (got == Some(Got::Settings) && running()) {
        return;
    }
    let mut found = match found(places) {
        Ok(found) => found,
        Err(e) => {
            log::warn!("no settings carried over: {e}");
            // Marked as taken in, so this reader is not told they are new.
            let next = if got.is_none() { Got::Nothing } else { Got::Missed };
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
    let window = place::read(&places.config);
    let Some(kept) = stores::read(places)? else {
        // It keeps the window's place as it quits, so someone has used it here.
        if window.is_some() {
            return Err(format!("no store under {}", places.data.display()).into());
        }
        return Ok(Map::new());
    };
    let mut found = converted(kept);
    if let Some(window) = window {
        found.insert(place::KEY.into(), window);
    }
    Ok(found)
}

fn converted(kept: BTreeMap<String, String>) -> Map<String, Value> {
    let read = |(key, text): (String, String)| forms::read(&key, &text).map(|value| (key, value));
    kept.into_iter().filter_map(read).collect()
}

fn take(prefs: &mut Prefs, mut found: Map<String, Value>) {
    // Lists of what is under way, so theirs joins what this app has begun since.
    for key in IN_HAND {
        if let (Some(Value::Array(own)), Some(Value::Array(theirs))) = (prefs.get(key), found.get(key)) {
            let new = theirs.iter().filter(|t| own.iter().all(|o| o["id"] != t["id"]));
            let all: Vec<Value> = own.iter().chain(new).cloned().collect();
            prefs.set(key, all);
        }
    }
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
