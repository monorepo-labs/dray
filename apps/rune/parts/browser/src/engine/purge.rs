//! Profiles on their way off the disk. Which they are is on the disk too, so a
//! quit before one goes only puts it off: what they hold is sign-ins.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use super::{Engine, browser_dir};

/// How long after a profile's last page closed its folder can go: Chromium
/// writes into it as they close.
const AFTER: Duration = Duration::from_secs(5);
/// How long until one that could not go, such as a filmed tab's, is tried again.
const AGAIN: Duration = Duration::from_secs(30);

/// Each folder, with the timer that is its own.
#[derive(Default)]
pub struct Purges {
    due: BTreeMap<String, u64>,
    last: u64,
}

fn file() -> PathBuf {
    browser_dir().join("dray-purge.json")
}

fn save(due: &BTreeMap<String, u64>) {
    let names: Vec<&String> = due.keys().collect();
    let saved = match names.is_empty() {
        true => std::fs::remove_file(file()).or_else(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(e),
        }),
        false => std::fs::write(file(), serde_json::json!(names).to_string()),
    };
    if let Err(e) = saved {
        log::warn!("browser: what is left to delete was not saved: {e}");
    }
}

/// The folders a last run did not get to.
pub fn left() -> Vec<String> {
    let read = std::fs::read(file()).ok();
    read.and_then(|names| serde_json::from_slice(&names).ok())
        .unwrap_or_default()
}

impl Purges {
    fn add(&mut self, folder: &str) -> u64 {
        self.last += 1;
        self.due.insert(folder.into(), self.last);
        self.last
    }

    /// Whether this timer is still the folder's.
    fn owns(&self, folder: &str, turn: u64) -> bool {
        self.due.get(folder) == Some(&turn)
    }
}

impl Engine {
    /// Takes a profile's folder off the disk once nothing writes into it.
    pub(super) fn purge(&mut self, folder: &str) {
        let turn = self.purges.add(folder);
        save(&self.purges.due);
        self.purge_in(AFTER, folder.into(), turn);
    }

    /// Keeps a session's folder: it has opened a tab again.
    pub(super) fn spare(&mut self, session: &str) {
        if self.purges.due.remove(session).is_some() {
            save(&self.purges.due);
        }
    }

    fn purge_in(&mut self, wait: Duration, folder: String, turn: u64) {
        self.later(wait, move |engine| {
            if !engine.purges.owns(&folder, turn) {
                return;
            }
            match engine.pages.delete_profile(&folder) {
                Ok(()) => {
                    engine.purges.due.remove(&folder);
                    save(&engine.purges.due);
                }
                Err(e) => {
                    log::debug!("browser profile {folder} stays for now: {e}");
                    engine.purge_in(AGAIN, folder, turn);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_asked_for_again_waits_anew() {
        let mut purges = Purges::default();
        let first = purges.add("a");
        assert!(purges.owns("a", first));
        let second = purges.add("a");
        assert!(!purges.owns("a", first) && purges.owns("a", second));
        purges.due.remove("a");
        assert!(!purges.owns("a", second), "one spared is kept");
    }
}
