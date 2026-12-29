//! Tasks on other machines, settled: their pages here close at once, as a
//! deleted task's do. This machine's server has its own closed by a call
//! (`close_session`), which no other server can make.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};
use ui_base::App;
use ui_base::store::Store;
use ui_base::store::servers::LOCAL;

use super::{close_session, find, find_mut};
use crate::calls::web;

/// The tasks elsewhere that have tabs here and were active when last looked at,
/// with whether each is on a machine made for it. One settled before its tabs
/// opened is never among them, so a page opened there stays.
#[derive(Default)]
pub struct Active(HashMap<String, bool>);

/// What the lists say of a task on another machine.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Listed {
    Active {
        cloud: bool,
    },
    Settled,
    /// On neither list, while its server answers.
    Nowhere,
    /// Its machine is off the list of them.
    Machineless,
    Unknown,
}

#[derive(Debug, PartialEq)]
enum Next {
    Stay,
    Close,
    /// It was settled or deleted with the app cut off from its server, or
    /// its list is only half read: the server knows which.
    Ask,
}

/// `None` for this machine's own.
fn listed(store: &Store, id: &str) -> Option<Listed> {
    let server = store.server_of(id);
    if server == LOCAL {
        return None;
    }
    let servers = &store.servers;
    Some(match store.anywhere(id) {
        Some(row) if row.archived => Listed::Settled,
        Some(_) => Listed::Active {
            cloud: servers.is_cloud(server),
        },
        None if servers.up(server) => Listed::Nowhere,
        None if !servers.unsure && !servers.remotes.contains_key(server) => Listed::Machineless,
        None => Listed::Unknown,
    })
}

impl Active {
    /// Its last tab closed: settled from here on, a page opened in it stays.
    fn tabless(&mut self, id: &str) {
        self.0.remove(id);
    }

    fn look(&mut self, id: &str, listed: Listed) -> Next {
        if let Listed::Active { cloud } = listed {
            self.0.insert(id.into(), cloud);
            return Next::Stay;
        }
        let Some(cloud) = self.0.get(id).copied() else {
            return Next::Stay;
        };
        match listed {
            Listed::Nowhere => return Next::Ask,
            Listed::Settled => {}
            // A machine made for a task goes as the task is settled. Any other was taken off by hand.
            Listed::Machineless if cloud => {}
            _ => return Next::Stay,
        }
        self.0.remove(id);
        Next::Close
    }
}

/// Closes the pages here of `session`, if it was settled on another machine since last looked at.
pub fn look(app: &mut App, session: &str) {
    let Some(engine) = find_mut(app) else { return };
    if !engine.tabs.all.iter().any(|t| t.session == session) {
        return engine.active.tabless(session);
    }
    let Some(listed) = listed(&app.store, session) else {
        return;
    };
    match find_mut(app).map(|e| e.active.look(session, listed)) {
        Some(Next::Close) => close(app, session),
        Some(Next::Ask) => ask(app, session),
        _ => {}
    }
}

/// [`look`] for every task with tabs here.
pub fn look_at_all(app: &mut App) {
    let tabs = find(app).into_iter().flat_map(|e| &e.tabs.all);
    let sessions: HashSet<String> = tabs.map(|t| t.session.clone()).collect();
    sessions.iter().for_each(|session| look(app, session));
}

fn ask(app: &mut App, session: &str) {
    let server = app.store.server_of(session).to_string();
    let (args, session) = (json!({ "sessionId": session }), session.to_string());
    app.call_to(Some(&server), "session_index_item", args, move |app, reply, _| {
        let over = reply.is_ok_and(|row| settled(&row));
        // It may have come back while the call was out.
        let back = matches!(listed(&app.store, &session), None | Some(Listed::Active { .. }));
        if over && !back && find_mut(app).is_some_and(|e| e.active.0.remove(&session).is_some()) {
            close(app, &session);
        }
    });
}

/// By its own server's row. None at all is a task deleted.
fn settled(row: &Value) -> bool {
    row.is_null() || row["archived"] == true
}

fn close(app: &mut App, session: &str) {
    web(app).forget(session);
    close_session(app, session);
}

#[cfg(test)]
mod tests {
    use ui_base::store::fixture::session_json;
    use ui_base::store::servers::Remote;

    use super::*;

    const ACTIVE: Listed = Listed::Active { cloud: false };

    fn row(archived: bool) -> Value {
        let cwd = json!({ "cwd": "dray://box/repo", "archived": archived });
        session_json("far", "Far", "2026-01-01T10:00:00Z", cwd)
    }

    fn connected(up: bool) -> Remote {
        Remote {
            connected: up,
            ..Remote::default()
        }
    }

    #[test]
    fn a_settle_elsewhere_closes_its_pages_once() {
        let mut active = Active::default();
        assert_eq!(active.look("far", ACTIVE), Next::Stay);
        assert_eq!(active.look("far", Listed::Settled), Next::Close);
        // A page opened in it since, and then a change to its row.
        assert_eq!(active.look("far", Listed::Settled), Next::Stay);
        assert_eq!(active.look("far", ACTIVE), Next::Stay);
        assert_eq!(
            active.look("far", Listed::Settled),
            Next::Close,
            "unsettled, then settled"
        );
    }

    #[test]
    fn a_page_opened_in_a_settled_task_stays() {
        let mut active = Active::default();
        for listed in [Listed::Settled, Listed::Nowhere, Listed::Machineless] {
            assert_eq!(active.look("far", listed), Next::Stay);
        }
    }

    #[test]
    fn a_page_opened_after_a_settle_without_tabs_stays() {
        let mut active = Active::default();
        active.look("far", ACTIVE);
        active.tabless("far");
        assert_eq!(active.look("far", Listed::Settled), Next::Stay);
    }

    #[test]
    fn a_task_whose_machine_went_is_settled_only_with_a_machine_of_its_own() {
        let mut active = Active::default();
        active.look("own", Listed::Active { cloud: true });
        active.look("vps", ACTIVE);
        assert_eq!(active.look("own", Listed::Unknown), Next::Stay);
        assert_eq!(active.look("own", Listed::Machineless), Next::Close);
        assert_eq!(active.look("vps", Listed::Machineless), Next::Stay);
        assert_eq!(active.look("vps", Listed::Nowhere), Next::Ask);
    }

    #[test]
    fn the_lists_are_read_as_they_stand() {
        let mut app = App::with_parts(&[]);
        let store = &mut app.store;
        store.servers.remotes.insert("box".into(), connected(true));
        store.event(
            "session_created",
            &session_json("here", "Here", "2026-01-01T10:00:00Z", json!({})),
        );
        assert_eq!(listed(store, "here"), None, "this machine's server says so itself");
        store.event_from("box", "session_created", &row(false));
        assert_eq!(listed(store, "far"), Some(ACTIVE));
        store.event_from("box", "session_changed", &row(true));
        assert_eq!(listed(store, "far"), Some(Listed::Settled));

        store.servers.note("lost", "box");
        assert_eq!(listed(store, "lost"), Some(Listed::Nowhere));
        store.servers.remotes.insert("box".into(), connected(false));
        assert_eq!(listed(store, "lost"), Some(Listed::Unknown));
        store.servers.remotes.clear();
        assert_eq!(listed(store, "lost"), Some(Listed::Machineless));
        store.servers.unsure = true;
        assert_eq!(listed(store, "lost"), Some(Listed::Unknown));
    }

    #[test]
    fn a_server_settles_what_the_lists_leave_open() {
        assert!(settled(&Value::Null) && settled(&row(true)));
        assert!(!settled(&row(false)));
    }
}
