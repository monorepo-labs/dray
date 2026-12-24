//! Set aside, or brought back, on a session whose server is down (#1050). This
//! Mac's server holds the flag and writes it to the session's server once that
//! answers. Until then the held value is drawn over the row the server last
//! sent, so the row sinks at once and does not bounce back up when a reconnect
//! reads the stale one again. A bot task's PR merged from here while its machine
//! is down holds a settle the same way (#1178).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, Utc};
use dray_core::servers::LOCAL;
use dray_core::store::SessionIndexItem;
use serde::Deserialize;
use serde_json::{Value, json};
use ui_wire::{Reply, Wire};

use crate::Host;
use crate::host::MACHINES_READ;

/// Said for a held settle whose worktree could not be removed, with its
/// `sessionId`, `title` and `error`.
pub const WORKTREE_KEPT: &str = "held_worktree_kept";

/// Said with a session's row once a flag held for it landed. Unlike a
/// `session_changed`, it says nothing of whether the session was read.
pub const SESSION_LANDED: &str = "session_landed";

/// One flag waiting on its server, as `held_flags.rs` spells it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HeldFlag {
    pub machine: String,
    pub session_id: String,
    /// Absent on a held settle.
    pub aside: Option<bool>,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
    /// The worktree goes too, once the settle lands.
    pub remove_worktree: Option<bool>,
    pub at: String,
}

#[derive(Default)]
pub struct Flags {
    pub held: Vec<HeldFlag>,
    /// Moves with every event, so a read outlived by one is dropped rather than
    /// putting back a list the event already replaced.
    generation: u64,
    /// When each session's flags were last written from here, so a send's undo
    /// never lands over a choice the reader made while it was out.
    written: HashMap<String, DateTime<Utc>>,
}

impl Flags {
    /// The one held for a session.
    pub fn of(&self, session: &str) -> Option<&HeldFlag> {
        self.held.iter().find(|h| h.session_id == session)
    }

    pub fn note_write(&mut self, session: &str) {
        self.written.insert(session.into(), Utc::now());
    }

    /// `item` with what is held for it drawn over. Bringing one back restarts
    /// the sidebar's three-day clock, which the server does with `modified`, so
    /// the held time stands in for it until the flag lands.
    pub fn over_one<'a>(&self, item: &'a SessionIndexItem) -> Cow<'a, SessionIndexItem> {
        // The newest wins where two are held for one session.
        let Some(held) = self.held.iter().rfind(|h| h.session_id == item.session_id) else {
            return Cow::Borrowed(item);
        };
        let mut item = item.clone();
        item.aside = held.aside.unwrap_or(item.aside);
        item.pinned = held.pinned.unwrap_or(item.pinned);
        item.archived = held.archived.unwrap_or(item.archived);
        let time = |at: &str| DateTime::parse_from_rfc3339(at).ok();
        let later = |a: Option<_>, b: Option<_>| a.zip(b).is_some_and(|(a, b)| a > b);
        if held.aside == Some(false) && later(time(&held.at), time(&item.modified)) {
            item.modified = held.at.clone();
        }
        Cow::Owned(item)
    }
}

/// Reads the list whole. Retried twice, since This Mac's server can be
/// mid-restart; one from before #1050 refuses every time and holds nothing.
pub(crate) fn read<H: Host>(app: &mut H) {
    read_again(app, 3);
}

fn read_again<H: Host>(app: &mut H, tries: u32) {
    let asked = app.machines().flags.generation;
    app.call_on(
        Some(LOCAL),
        "held_session_flags",
        json!({}),
        move |app, reply| match reply {
            Ok(list) => {
                let flags = &mut app.machines().flags;
                if flags.generation == asked
                    && let Some(held) = crate::host::read("the held flags", list)
                {
                    flags.held = held;
                    app.hear(LOCAL, MACHINES_READ, Value::Null);
                }
            }
            Err(_) if tries > 1 => app.after(Duration::from_secs(2), move |app| read_again(app, tries - 1)),
            Err(_) => {}
        },
    );
}

pub(crate) fn changed<H: Host>(app: &mut H, payload: &Value) {
    let flags = &mut app.machines().flags;
    flags.generation += 1;
    if let Some(held) = crate::host::read("the held flags", payload["held"].clone()) {
        flags.held = held;
    }
    for landed in payload["landed"].as_array().into_iter().flatten() {
        let server = landed["server"].as_str().unwrap_or(LOCAL);
        // The row as its own server answered, in case its own
        // `session_changed` is still on the way.
        let mut item = landed["item"].clone();
        app.wire().qualify_record(&mut item, server);
        let told = json!({ "sessionId": item["sessionId"], "title": item["title"], "error": landed["worktreeError"] });
        // Ahead of the row, which takes the task off the list that says where it was.
        if told["error"].is_string() {
            app.hear(server, WORKTREE_KEPT, told);
        }
        app.hear(server, SESSION_LANDED, item);
    }
}

/// The server a task's bot is on: its topmost ancestor this app holds a row
/// for. `None` where that is This Mac or the task's own server, which see the
/// flag already; any other is shown it by This Mac's server (#1932), or its
/// card and phones keep reading the down machine's last word.
pub fn bot_server_of(items: &[SessionIndexItem], wire: &Wire, session: &str) -> Option<String> {
    let parents: HashMap<&str, Option<&str>> = items
        .iter()
        .map(|i| (i.session_id.as_str(), i.parent_session_id.as_deref()))
        .collect();
    let mut seen = HashSet::from([session]);
    let mut top = None;
    let mut next = parents.get(session).copied().flatten();
    while let Some(id) = next.filter(|id| parents.contains_key(id) && seen.insert(id)) {
        top = Some(id);
        next = parents[id];
    }
    let server = wire.server_of_session(top?);
    (server != LOCAL && server != wire.server_of_session(session)).then_some(server)
}

/// A server the app follows through another is in no list This Mac's server
/// keeps, so a hold says how to reach it, or it is dropped as one removed.
fn via<H: Host>(app: &mut H, server: &str) -> Value {
    match app.machines().servers.relay_of(server) {
        Some((parent, machine)) => json!({ "parent": parent, "machine": machine }),
        None => Value::Null,
    }
}

/// Holds `aside` (and `pinned`) for a session on `server`, which is down.
/// `bot` is [`bot_server_of`] it.
pub fn hold_flags<H: Host>(
    app: &mut H,
    server: &str,
    session: &str,
    (aside, pinned): (bool, Option<bool>),
    bot: Option<String>,
    done: impl FnOnce(&mut H, Reply) + Send + 'static,
) {
    let args = json!({
        "machine": server, "sessionId": session, "aside": aside, "pinned": pinned,
        "bot": bot, "via": via(app, server),
    });
    app.call_on(Some(LOCAL), "hold_session_flags", args, done);
}

/// Holds a settle for a bot task on `server`, which is down, after its PR was
/// merged from here: the work has landed, and only that server can stop the
/// task's child and remove its worktree.
pub fn hold_settle<H: Host>(
    app: &mut H,
    server: &str,
    session: &str,
    remove_worktree: bool,
    bot: Option<String>,
    done: impl FnOnce(&mut H, Reply) + Send + 'static,
) {
    let args = json!({
        "machine": server, "sessionId": session, "removeWorktree": remove_worktree,
        "bot": bot, "via": via(app, server),
    });
    app.call_on(Some(LOCAL), "hold_session_settle", args, done);
}

/// Drops a held flag before a newer write goes to its server. Done once any
/// flush writing it has finished, so that write lands after it.
pub fn unhold_flags<H: Host>(app: &mut H, session: &str, done: impl FnOnce(&mut H, Reply) + Send + 'static) {
    if app.machines().flags.of(session).is_none() {
        return done(app, Ok(Value::Null));
    }
    app.call_on(
        Some(LOCAL),
        "unhold_session_flags",
        json!({ "sessionId": session }),
        done,
    );
}

/// A message reached a session that had `was` held when it went out, at `sent`:
/// the message brought it back, so the hold goes. A Set aside that a flush wrote
/// meanwhile may have landed after the message, so it is undone there, unless
/// the reader has set flags on the session since.
pub fn settle_after_send<H: Host>(app: &mut H, was: HeldFlag, sent: DateTime<Utc>) {
    let args = json!({ "sessionId": was.session_id, "at": was.at });
    app.call_on(Some(LOCAL), "release_held_flag", args, move |app, reply| {
        let released = match reply {
            Ok(released) => released,
            Err(e) => return log::warn!("could not settle a held flag: {e}"),
        };
        let since = app
            .machines()
            .flags
            .written
            .get(&was.session_id)
            .is_some_and(|at| *at > sent);
        if released != "landed" || was.aside != Some(true) || since {
            return;
        }
        let args = json!({ "sessionId": was.session_id, "aside": false });
        let server = app.wire().server_of_session(&was.session_id);
        app.call_on(Some(&server), "set_session_flags", args, |_, reply| {
            if let Err(e) = reply {
                log::warn!("could not settle a held flag: {e}");
            }
        });
    });
}

/// `server` just connected: its held flags go now rather than on the timer.
pub(crate) fn flush<H: Host>(app: &mut H, server: &str) {
    if app.machines().flags.held.iter().any(|h| h.machine == server) {
        app.call_on(Some(LOCAL), "flush_held_flags", json!({ "machine": server }), |_, _| {});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, up};

    fn row(id: &str, more: Value) -> SessionIndexItem {
        crate::testing::row(id, more)
    }

    fn held(session: &str, more: impl Fn(&mut HeldFlag)) -> Flags {
        let mut flag = HeldFlag {
            machine: "boat".into(),
            session_id: session.into(),
            aside: Some(true),
            at: "2026-11-14T00:00:00Z".into(),
            ..HeldFlag::default()
        };
        more(&mut flag);
        Flags {
            held: vec![flag],
            ..Flags::default()
        }
    }

    const BEFORE: &str = "2026-11-10T00:00:00Z";

    #[test]
    fn sinks_a_held_row_and_leaves_the_rest_alone() {
        let items = [row("a", json!({})), row("b", json!({ "pinned": true }))];
        let flags = held("b", |f| f.pinned = Some(false));
        let out = items.each_ref().map(|i| flags.over_one(i));
        assert!(!out[0].aside);
        assert!(out[1].aside && !out[1].pinned && out[1].modified == BEFORE);
    }

    #[test]
    fn brings_one_back_on_the_held_time_so_the_three_day_clock_restarts() {
        let flags = held("a", |f| f.aside = Some(false));
        let out = flags.over_one(&row("a", json!({ "aside": true }))).into_owned();
        assert!(!out.aside && !out.pinned);
        assert_eq!(out.modified, "2026-11-14T00:00:00Z");
    }

    #[test]
    fn never_moves_a_newer_rows_time_back() {
        let newer = "2026-11-15T00:00:00Z";
        let flags = held("a", |f| f.aside = Some(false));
        assert_eq!(flags.over_one(&row("a", json!({ "modified": newer }))).modified, newer);
    }

    #[test]
    fn draws_a_held_settle_as_settled_and_leaves_set_aside_and_the_time_alone() {
        let flags = held("a", |f| (f.aside, f.archived) = (None, Some(true)));
        let out = flags.over_one(&row("a", json!({ "aside": true }))).into_owned();
        assert!(out.archived && out.aside && out.modified == BEFORE);
    }

    #[test]
    fn names_the_server_a_tasks_bot_is_on_however_deep_the_task() {
        // A bot chat on a VPS, its task on a sandbox, and that task's own sub-task.
        let sessions = Wire::fixture(Default::default());
        for (id, server) in [
            ("chat", "vps"),
            ("task", "boat"),
            ("sub", "boat"),
            ("local-task", "boat"),
        ] {
            sessions.note_session(id, server);
        }
        let child = |id, of| row(id, json!({ "parentSessionId": of }));
        let items = [
            row("chat", json!({})),
            child("task", "chat"),
            child("sub", "task"),
            row("mac-chat", json!({})),
            child("local-task", "mac-chat"),
            child("orphan", "nowhere"),
            child("a", "b"),
            child("b", "a"),
        ];
        let of = |id| bot_server_of(&items, &sessions, id);
        assert_eq!(of("task").as_deref(), Some("vps"));
        assert_eq!(of("sub").as_deref(), Some("vps"));
        // This Mac or the task's own server already holds it.
        for id in ["local-task", "chat", "orphan", "a", "unknown"] {
            assert_eq!(of(id), None, "{id}");
        }
    }

    #[test]
    fn a_read_outlived_by_a_change_is_dropped() {
        let mut app = Fake {
            slow: true,
            ..Fake::default()
        };
        read(&mut app);
        let now = json!([{ "machine": "vps", "sessionId": "s", "aside": true, "at": BEFORE }]);
        app.hear(LOCAL, "held_flags_changed", json!({ "held": now, "landed": [] }));
        app.land_next(Ok(json!([])));
        assert!(app.machines.flags.of("s").is_some());
    }

    #[test]
    fn a_failed_read_is_tried_twice_more() {
        let mut app = Fake::default();
        app.replies
            .extend([Err("down".into()), Err("down".into()), Err("down".into())]);
        read(&mut app);
        for _ in 0..4 {
            app.tick();
        }
        assert_eq!(app.commands().len(), 3);
    }

    #[test]
    fn a_landed_row_is_heard_as_its_own_server_sent_it() {
        let mut app = Fake::default();
        let landed = json!([{ "server": "vps", "item": { "sessionId": "s", "title": "T", "cwd": "/r" }, "worktreeError": "busy" }]);
        app.hear(LOCAL, "held_flags_changed", json!({ "held": [], "landed": landed }));
        assert_eq!(app.heard[1].2["cwd"], "dray://vps/r");
        assert_eq!(
            (app.heard[1].0.as_str(), app.heard[1].1.as_str()),
            ("vps", SESSION_LANDED)
        );
        assert_eq!(
            app.heard[0].2,
            json!({ "sessionId": "s", "title": "T", "error": "busy" })
        );
        assert_eq!(app.machines.from(), LOCAL);
    }

    #[test]
    fn a_servers_held_flags_go_when_it_is_back() {
        let mut app = Fake::default();
        app.machines.flags = held("s", |_| {});
        app.hear("vps", "live_state", json!({ "asks": [] }));
        assert!(app.commands().is_empty());
        app.hear("boat", "live_state", json!({ "asks": [] }));
        assert_eq!(app.commands(), ["local flush_held_flags"]);
    }

    #[test]
    fn a_hold_says_how_to_reach_a_machine_followed_through_another() {
        let mut app = Fake::default();
        up(&mut app, "vps", true);
        let far = json!({ "via": "vps", "viaMachine": "m1" });
        app.machines.servers.list.push(crate::fixture::server("far", far));
        app.commands();
        hold_flags(&mut app, "far", "s", (true, None), None, |_, _| {});
        hold_settle(&mut app, "vps", "s", true, Some("bot".into()), |_, _| {});
        let sent = app.take_sent();
        assert_eq!(
            sent[0].args,
            json!({ "machine": "far", "sessionId": "s", "aside": true, "pinned": null, "bot": null,
                    "via": { "parent": "vps", "machine": "m1" } })
        );
        assert_eq!(
            sent[1].args,
            json!({ "machine": "vps", "sessionId": "s", "removeWorktree": true, "bot": "bot", "via": null })
        );
    }

    #[test]
    fn a_send_undoes_a_set_aside_that_landed_under_it_unless_the_reader_chose_since() {
        let sent = Utc::now();
        let undone = |released: &str, aside, chose: bool| {
            let mut app = Fake::default();
            app.wire.note_session("s", "vps");
            if chose {
                app.machines.flags.note_write("s");
            }
            app.replies.push_back(Ok(released.into()));
            let was = held("s", |f| f.aside = Some(aside)).held.remove(0);
            settle_after_send(&mut app, was, sent);
            app.commands().len() == 2
        };
        assert!(undone("landed", true, false));
        assert!(!undone("held", true, false));
        assert!(!undone("landed", false, false));
        assert!(!undone("landed", true, true));
    }

    #[test]
    fn unholding_asks_only_where_one_is_held() {
        let mut app = Fake::default();
        unhold_flags(&mut app, "s", |_, _| {});
        assert!(app.commands().is_empty());
        app.machines.flags = held("s", |_| {});
        unhold_flags(&mut app, "s", |_, _| {});
        assert_eq!(app.commands(), ["local unhold_session_flags"]);
    }
}
