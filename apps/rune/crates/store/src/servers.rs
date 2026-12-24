//! Which server a session lives on. Another machine's paths are spelled
//! `dray://<server>/path`, so a session's folder says whose it is.
//!
//! Only this machine's server is dialled today: `machines` fills in the rest.

use std::collections::HashMap;

pub type ServerId = String;

/// This machine's own server.
pub const LOCAL: &str = "local";

const SCHEME: &str = "dray://";

/// A server that is not this machine's.
#[derive(Clone, Debug, Default)]
pub struct Remote {
    pub name: String,
    pub connected: bool,
    /// A Dray Cloud machine, which comes and goes with its task.
    pub cloud: bool,
}

#[derive(Debug, Default)]
pub struct Servers {
    pub remotes: HashMap<ServerId, Remote>,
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

    pub fn is_cloud(&self, server: &str) -> bool {
        self.remotes.get(server).is_some_and(|r| r.cloud)
    }

    /// Whether a server that is not this machine's can be asked now.
    pub fn reaches(&self, server: &str) -> bool {
        self.remotes.get(server).is_some_and(|r| r.connected)
    }
}

/// A path as its own machine spells it, and whose it is.
pub fn split_path(path: &str) -> (&str, &str) {
    let Some(rest) = path.strip_prefix(SCHEME) else {
        return (LOCAL, path);
    };
    let Some(slash) = rest.find('/') else {
        return (rest, "/");
    };
    let (server, path) = rest.split_at(slash);
    let path = if windows_root(&path[1..]) { &path[1..] } else { path };
    (server, path)
}

pub fn server_of(path: &str) -> &str {
    split_path(path).0
}

/// `path` as this app keys it on `server`. A relative or already qualified one
/// comes back untouched.
pub fn qualify(path: &str, server: &str) -> String {
    let slash = path.starts_with('/');
    if server == LOCAL || !(slash || windows_root(path)) {
        return path.into();
    }
    format!("{SCHEME}{server}{}{path}", if slash { "" } else { "/" })
}

fn windows_root(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with(r"\\") || b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\')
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
