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

impl Servers {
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
        for (id, _) in self.servers.remotes.iter().filter(|(_, r)| r.connected) {
            if remotes.get(id).is_none_or(|r| !r.connected) {
                self.seen.told.remove(id);
            }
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
