//! Which server a session lives on. Another machine's paths are spelled
//! `dray://<server>/path`, so a session's folder says whose it is.

use std::collections::HashMap;

use dray_core::store::SessionIndexItem;

use crate::Store;

pub type ServerId = String;

pub use crate::place::{qualify, server_of, split as split_path};

/// This machine's own server.
pub const LOCAL: &str = "local";

/// A server that is not this machine's.
#[derive(Clone, Debug, Default)]
pub struct Remote {
    pub name: String,
    /// The name it is saved under, which is what an error calls it: `name` shows
    /// a task's machine as its provider.
    pub saved: String,
    pub connected: bool,
    /// A Dray Cloud machine, which comes and goes with its task.
    pub cloud: bool,
    /// Where it sits in the list of them.
    pub at: usize,
    /// Turned off in Settings, which takes its rows and bots off the lists.
    pub off: bool,
    /// Its active list as last read, for while it is stopped.
    pub kept: Option<Vec<SessionIndexItem>>,
}

#[derive(Debug, Default)]
pub struct Servers {
    /// Kept in step with the app's own list by [`crate::Store::set_remotes`].
    pub remotes: HashMap<ServerId, Remote>,
    /// The saved list was not read in time, so `remotes` may lack a machine for
    /// the whole run: nothing may be deleted for being on none of them.
    pub unsure: bool,
    /// Where each session lives, absent for this machine's.
    homes: HashMap<String, ServerId>,
}

/// What this machine is called where its server is named.
pub(crate) const OURS: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This machine"
};

/// Whether `message` says the server going by any of `known` could not be
/// reached, which stops being true once it answers.
fn unreachable_failure(message: &str, server: &str, known: &[&str]) -> bool {
    let said = message.to_lowercase();
    // This machine's server goes by the name the core gives it on every platform.
    let own: &[&str] = if server == LOCAL {
        &["This Mac", "dray-serve"]
    } else {
        &[]
    };
    let mut names = known.iter().chain(own).chain(&["the server"]).map(|n| n.to_lowercase());
    names.any(|n| {
        [
            format!("{n} is not connected"),
            format!("lost the connection to {n}"),
            format!("could not reach {n}"),
        ]
        .iter()
        .any(|sign| said.contains(sign))
    })
}

impl Servers {
    /// Whether all `message` says is that `server` was out of reach.
    pub(crate) fn unreached(&self, message: &str, server: &str) -> bool {
        match self.remotes.get(server) {
            Some(r) => unreachable_failure(message, server, &[&r.name, &r.saved]),
            None if server == LOCAL => unreachable_failure(message, server, &[OURS]),
            None => unreachable_failure(message, server, &[server]),
        }
    }

    pub fn of(&self, session: &str) -> &str {
        self.homes.get(session).map_or(LOCAL, String::as_str)
    }

    /// Say it only where `server` itself named the session, or its every call
    /// goes to a machine it is not on.
    pub fn note(&mut self, session: &str, server: &str) {
        if server == LOCAL {
            self.homes.remove(session);
        } else {
            self.homes.insert(session.into(), server.into());
        }
    }

    /// Whether `server`'s rows belong on screen: on the list and turned on.
    pub fn shown(&self, server: &str) -> bool {
        server == LOCAL || self.remotes.get(server).is_some_and(|r| !r.off)
    }

    /// Every server that can be asked now, this machine's first.
    pub fn answering(&self) -> Vec<ServerId> {
        let up = self.on().into_iter().filter(|id| self.reaches(id));
        std::iter::once(LOCAL.into()).chain(up).collect()
    }

    pub fn is_cloud(&self, server: &str) -> bool {
        self.remotes.get(server).is_some_and(|r| r.cloud)
    }

    /// Whether a server that is not this machine's can be asked now.
    pub fn reaches(&self, server: &str) -> bool {
        self.remotes.get(server).is_some_and(|r| r.connected)
    }

    /// Whether `server` can be asked anything. This machine always counts: a
    /// call waits for it.
    pub fn up(&self, server: &str) -> bool {
        server == LOCAL || self.reaches(server)
    }

    /// The other machines the lists draw, as they are listed.
    pub fn on(&self) -> Vec<ServerId> {
        let mut on: Vec<_> = self.remotes.iter().filter(|(_, r)| !r.off).collect();
        on.sort_by_key(|(id, r)| (r.at, *id));
        on.into_iter().map(|(id, _)| id.clone()).collect()
    }
}

impl Store {
    /// The other machines as they now stand. One that dropped has forgotten
    /// which chats are open here.
    pub fn set_remotes(&mut self, remotes: HashMap<ServerId, Remote>) {
        let was = self.servers.remotes.iter().filter(|(_, r)| r.connected);
        let dropped = was.filter(|(id, _)| remotes.get(*id).is_none_or(|r| !r.connected));
        for id in dropped.map(|(id, _)| id.clone()).collect::<Vec<_>>() {
            self.seen.told.remove(&id);
            self.copies_dropped(&id);
        }
        for id in self.servers.remotes.keys().filter(|id| !remotes.contains_key(*id)) {
            let gone = |session: &str| self.servers.of(session) == id;
            self.kept.forget_all(gone);
        }
        self.servers.remotes = remotes;
        self.rebuild_bots();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_names_its_server_and_comes_back_whole() {
        assert_eq!(split_path("/repo"), (LOCAL, "/repo"));
        assert_eq!(split_path("dray://box/repo"), ("box", "/repo"));
        assert_eq!(split_path("dray://box/C:\\repo"), ("box", "C:\\repo"));
        assert_eq!(split_path("dray://box"), ("box", "/"));
        for path in ["/repo", "C:/repo", r"\\nas\repo"] {
            assert_eq!(split_path(&qualify(path, "box")), ("box", path));
        }
        assert_eq!(qualify("src/a.rs", "box"), "src/a.rs");
        assert_eq!(qualify("dray://box/repo", "box"), "dray://box/repo");
        assert_eq!(qualify("/repo", LOCAL), "/repo");
    }

    #[test]
    fn a_session_is_this_machines_until_another_says_so() {
        let mut servers = Servers::default();
        assert_eq!(servers.of("s"), LOCAL);
        servers.note("s", "box");
        assert_eq!(servers.of("s"), "box");
        servers.note("s", LOCAL);
        assert_eq!(servers.of("s"), LOCAL);
    }
}

/// `network.test.ts`: a failure to reach a server that is back.
#[cfg(test)]
mod reach_tests {
    use super::*;

    #[test]
    fn is_known_by_the_servers_name() {
        assert!(unreachable_failure("vps is not connected", "vps-id", &["vps"]));
        assert!(unreachable_failure("lost the connection to vps", "vps-id", &["vps"]));
        assert!(!unreachable_failure("box is not connected", "vps-id", &["vps"]));
    }

    #[test]
    fn knows_a_tasks_machine_by_the_name_it_is_saved_under() {
        let said = "lost the connection to cloud-12345678";
        assert!(unreachable_failure(said, "c1", &["Instabox", "cloud-12345678"]));
    }

    #[test]
    fn knows_this_machines_server_by_every_name_it_goes_by() {
        let here = |said| unreachable_failure(said, LOCAL, &["This machine"]);
        assert!(here("This Mac is not connected"));
        assert!(here("could not reach dray-serve at ws://127.0.0.1:1"));
    }

    #[test]
    fn this_machines_coming_back_takes_its_own_failure_down() {
        let error = Some(format!("lost the connection to {OURS}"));
        let mut store = Store {
            error,
            ..Store::default()
        };
        store.event("live_state", &serde_json::json!({}));
        assert_eq!(store.error, None);
    }

    #[test]
    fn leaves_a_failure_of_something_else_up() {
        assert!(!unreachable_failure("Could not reach GitHub", LOCAL, &["This machine"]));
        assert!(!unreachable_failure("vps: no such folder", "vps-id", &["vps"]));
    }
}
