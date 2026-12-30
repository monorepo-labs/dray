//! Profiles on their way off the disk. Which they are is on the disk too, so a
//! quit before one goes only puts it off: what they hold is sign-ins.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use ui_base::store::Store;
use ui_base::store::servers::{LOCAL, Remote};
use ui_base::{App, NewTaskBrowser};
use uuid::Uuid;

use super::profiles::{self, Profiles};
use super::{Engine, browser_dir, files, find_mut};

/// How long after a profile's last page closed its folder can go: Chromium
/// writes into it as they close.
pub(super) const AFTER: Duration = Duration::from_secs(5);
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
    let names: Vec<String> = due.keys().cloned().collect();
    files::aside(move || write(&names));
}

fn write(names: &[String]) {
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
    let named: Vec<String> = read
        .and_then(|names| serde_json::from_slice(&names).ok())
        .unwrap_or_default();
    let profiles = profiles::read();
    let left: BTreeMap<String, u64> = named
        .iter()
        .filter(|name| may_go(name, &profiles))
        .map(|name| (name.clone(), 0))
        .collect();
    if left.len() != named.len() {
        save(&left);
    }
    left.into_keys().collect()
}

/// Whether a name read off the disk is one this app would have put there: a
/// session's folder, or a profile's no longer listed.
fn may_go(name: &str, profiles: &Profiles) -> bool {
    match name.strip_prefix("profile-") {
        // By any case, as the disks of a Mac and of Windows read it.
        Some(id) => !id.is_empty() && profiles.profiles.iter().all(|p| !p.id.eq_ignore_ascii_case(id)),
        None => Uuid::parse_str(name).is_ok(),
    }
}

/// The active sessions, once every server's list says so. `None` until then, and
/// where this machine's is empty, since a missing index reads as no sessions.
fn live(store: &Store) -> Option<HashSet<&str>> {
    let read = |server: &str| store.lists_read.contains(server);
    let known = |(id, remote): (&String, &Remote)| remote.kept.is_some() || !remote.off && read(id);
    if store.servers.unsure || !read(LOCAL) || !store.servers.remotes.iter().all(known) {
        return None;
    }
    let kept = store.servers.remotes.values().filter_map(|r| r.kept.as_ref()).flatten();
    let rows = store.sessions.iter().filter(|i| !i.archived);
    let here = rows.clone().any(|i| store.server_of(&i.session_id) == LOCAL);
    here.then(|| rows.chain(kept).map(|i| i.session_id.as_str()).collect())
}

/// Deletes what sessions no longer listed left here, once: tasks settled or
/// deleted while the app was closed, and pages opened for one never sent. The
/// server's own sweep (`sweep_browser_profiles`) does not know this folder.
pub fn sweep(app: &mut App) {
    if find_mut(app).is_none_or(|e| e.unswept.is_empty()) {
        return;
    }
    let Some(live) = live(&app.store) else { return };
    let coming = app.part::<NewTaskBrowser>().map(NewTaskBrowser::id);
    let stays: HashSet<String> = live.into_iter().chain(coming).map(String::from).collect();
    let Some(engine) = find_mut(app) else { return };
    for session in std::mem::take(&mut engine.unswept) {
        // An agent may browse for a session no list names.
        let open = engine.tabs.all.iter().any(|t| t.session == session && t.page.is_some());
        if stays.contains(&session) || open {
            continue;
        }
        engine.drop_session(&session);
        // At once: none of its pages ran, so nothing is still writing there.
        if engine.pages.delete_profile(&session).is_err() {
            engine.purge(&session);
        }
    }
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
                Err(e) if engine.pages.profile_dir(&folder).is_none() => {
                    log::warn!("browser: {folder} is let go of: {e}");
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
    use serde_json::json;
    use ui_base::fixture;
    use ui_base::rune::Tx;
    use ui_base::servers::fixture::server_json;
    use ui_base::store::fixture::session_json;

    use super::*;

    const GONE: &str = "0b7c3f2e-1111-4222-8333-944455556666";

    #[test]
    fn only_a_folder_of_ours_is_taken_from_the_file() {
        let profiles: Profiles = serde_json::from_value(json!({
            "profiles": [{ "id": "default", "name": "Shared" }, { "id": "ab12", "name": "Work" }]
        }))
        .unwrap();
        for name in [GONE, "profile-cd34"] {
            assert!(may_go(name, &profiles), "{name}");
        }
        for name in [
            "",
            "Default",
            "shots",
            "..",
            "profile-",
            "profile-ab12",
            "profile-default",
            "profile-DEFAULT",
        ] {
            assert!(!may_go(name, &profiles), "{name}");
        }
    }

    #[test]
    fn nothing_is_swept_until_every_list_is_read() {
        let mut app = App::with_parts(&[]);
        fixture::world(&mut app);
        let store = &mut app.store;
        let rows = store.sessions.clone();
        let active = rows[0].session_id.clone();
        store.lists_read.clear();
        assert!(live(store).is_none(), "rows events brought are not the list");
        store.land_sessions(json!([]));
        assert!(live(store).is_none(), "an empty list may be a missing one");
        let mut settled = rows[1].clone();
        settled.archived = true;
        store.land_sessions(json!([rows[0], settled]));
        assert_eq!(live(store), Some(HashSet::from([active.as_str()])));

        store.servers.remotes.insert("box".into(), Remote::default());
        assert!(live(store).is_none(), "a machine not heard from");
        let mut far = rows[1].clone();
        far.session_id = GONE.into();
        let kept = Some(vec![far]);
        store.servers.remotes.insert(
            "box".into(),
            Remote {
                kept,
                ..Remote::default()
            },
        );
        assert_eq!(live(store), Some(HashSet::from([active.as_str(), GONE])));
        store.servers.unsure = true;
        assert!(live(store).is_none(), "a machine may be missing from the list");
    }

    #[test]
    fn a_task_on_a_server_not_yet_connected_keeps_its_folder() {
        const AT: &str = "2026-01-01T10:00:00Z";
        let list = |id: &str| json!([session_json(id, id, AT, json!({}))]);
        let mut app = App::with_parts(&[]);
        app.answer_with(&["list_session_index_items"], move |_, _| Ok(list("here")));
        app.answer_elsewhere(move |_, cmd, _| match cmd {
            "list_session_index_items" => Ok(list(GONE)),
            _ => Ok(json!([])),
        });
        let hear = |app: &mut App, from: &str, name: &str, said| app.heard_from(from, name, said, &mut Tx::default());
        let status = |status: &str| json!([server_json("box", json!({ "status": status }))]);
        hear(&mut app, LOCAL, "servers_changed", status("connecting"));
        hear(&mut app, LOCAL, "live_state", json!({}));
        assert!(app.store.lists_read.contains(LOCAL));
        assert!(live(&app.store).is_none(), "its tasks are not known yet");

        hear(&mut app, LOCAL, "servers_changed", status("connected"));
        hear(&mut app, "box", "live_state", json!({}));
        assert_eq!(live(&app.store), Some(HashSet::from(["here", GONE])));
        // Nor is one lost as its server drops again.
        hear(&mut app, LOCAL, "servers_changed", status("disconnected"));
        assert!(live(&app.store).is_none_or(|live| live.contains(GONE)));
    }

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
