//! What the reader does to a task: settle, pin, set aside, rename, hand over,
//! delete (the index half of `useSessions.ts`). Forking is with the sends.
//!
//! A row is replaced from what the server sent back and never from what was
//! asked, so a failed write leaves the list as the disk has it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use dray_core::bots::Bot;
use dray_core::store::{SessionIndexItem, SessionStatus};
use serde_json::{Value, json};

use crate::effect::{Effect, Reply, Then, nobody};
use crate::load::parse;
use crate::servers::{LOCAL, server_of};
use crate::{Read, Store, crew};

/// The flags to write. `None` leaves one alone, so a click writes only its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub archived: Option<bool>,
    pub pinned: Option<bool>,
    pub hidden: Option<bool>,
    pub aside: Option<bool>,
}

impl Flags {
    pub fn settled(on: bool) -> Flags {
        Flags {
            archived: Some(on),
            ..Flags::default()
        }
    }

    pub fn pinned(on: bool) -> Flags {
        Flags {
            pinned: Some(on),
            ..Flags::default()
        }
    }

    pub fn aside(on: bool) -> Flags {
        Flags {
            aside: Some(on),
            ..Flags::default()
        }
    }
}

/// Who asked for a worktree to go, which decides whether a failure is said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The reader, who has been shown it gone.
    Asked,
    /// The reader, on the card a settle raised. React looks the task's name up
    /// in a list it has left by then, so a failure names none.
    Card,
    /// Dray itself, over a tree that was already missing.
    Tidy,
}

/// What is out, that a second press or an event must not start again.
#[derive(Default)]
pub(crate) struct Acts {
    /// Worktrees being removed, and for good once one is gone.
    removing: HashSet<String>,
    /// Cloud machines on their way out.
    retiring: HashSet<String>,
    /// Flag writes still waiting on each cloud machine's reply.
    writes: HashMap<String, usize>,
    /// Checks put off for one.
    deferred: HashSet<String>,
}

/// A row back from a write, `None` where the server knows no such session.
type Row = Option<SessionIndexItem>;

type Job = Box<dyn FnOnce(&mut Store, Then) + Send>;

impl Store {
    /// Sends a write whose failure costs nothing worth saying.
    fn quietly(&mut self, id: &str, cmd: &'static str, args: Value) {
        self.call(id, cmd, args, move |_, reply| {
            if let Err(e) = reply {
                log::warn!("{cmd}: {e}");
            }
        });
    }

    /// Runs `jobs` side by side, and `then` once the last has answered.
    fn all(&mut self, jobs: Vec<Job>, then: Then) {
        if jobs.is_empty() {
            return then(self, true);
        }
        let left = Arc::new(Mutex::new((jobs.len(), Some(then))));
        for job in jobs {
            let left = left.clone();
            let answered = move |store: &mut Store, _| {
                let mut held = left.lock().expect("never poisoned");
                held.0 -= 1;
                let last = if held.0 == 0 { held.1.take() } else { None };
                drop(held);
                if let Some(then) = last {
                    then(store, true);
                }
            };
            job(self, Box::new(answered));
        }
    }

    /// Files an entry as its server now has it, and lets a cloud machine go
    /// with its last task.
    pub(crate) fn apply(&mut self, item: SessionIndexItem) {
        let machine = item.archived.then(|| server_of(&item.cwd).to_string());
        self.place(item);
        if let Some(machine) = machine {
            self.retire_if_done(&machine);
        }
    }

    /// Reads one row again and files it.
    pub(crate) fn reread(&mut self, id: &str, then: Then) {
        let (about, at) = (id.to_string(), self.clock);
        let args = json!({ "sessionId": id });
        self.call(id, "session_index_item", args, move |store, reply| {
            match parse::<Row>(reply) {
                Ok(Some(mut row)) if !store.moved_since(&about, at) => {
                    store.retitle(&mut row, at);
                    store.apply(row);
                }
                Ok(_) => {}
                Err(e) => log::warn!("could not reread {about}: {e}"),
            }
            then(store, true);
        });
    }

    /// Writes a session's flags, and carries a settle on to its hidden children.
    pub fn set_flags(&mut self, id: &str, flags: Flags, then: Then) {
        let (server, here) = (self.server_of(id).to_string(), self.moves);
        if flags.archived == Some(true) && !self.servers.up(&server) {
            // Only its own server can stop the child, so the task is stuck there.
            if !self.servers.is_cloud(&server) {
                let name = self.server_name(&server);
                let why = format!(
                    "{name} isn't connected, so this task can't be settled there. To clear its tasks from here, remove {name} in Settings → Servers."
                );
                self.fail(here, why);
                return then(self, false);
            }
            // Its machine goes with it, so a stopped one is not woken to write
            // a flag it is about to lose.
            if self.kept_live(Some(id), &server) == Some(false) {
                return self.retire(&server, then);
            }
        }
        if flags.archived.is_none() {
            return self.write_flags(id, flags, Vec::new(), here, then);
        }
        // Asked before the write, while the parent's server can still say.
        let about = id.to_string();
        self.children_elsewhere(id, move |store, away| {
            store.write_flags(&about, flags, away, here, then);
        });
    }

    fn write_flags(&mut self, id: &str, flags: Flags, away: Vec<String>, here: u64, then: Then) {
        let server = self.server_of(id).to_string();
        let machine = Some(server.clone()).filter(|s| self.servers.is_cloud(s));
        if let Some(machine) = &machine {
            *self.acts.writes.entry(machine.clone()).or_default() += 1;
        }
        let args = json!({
            "sessionId": id, "archived": flags.archived, "pinned": flags.pinned,
            "hidden": flags.hidden, "aside": flags.aside,
        });
        let id = id.to_string();
        self.call_server(server, "set_session_flags", args, move |store, reply| {
            if let Some(machine) = machine {
                store.flags_written(&machine);
            }
            match parse::<Row>(reply) {
                Ok(Some(row)) => {
                    store.apply(row);
                    // The server walked the whole tree and decided. This list
                    // may not hold all of it, so each child is read back.
                    let under = match flags.archived {
                        Some(_) => store.held_under(&id),
                        None => Vec::new(),
                    };
                    let read = |id: String| -> Job { Box::new(move |store, then| store.reread(&id, then)) };
                    let carried = Flags {
                        archived: flags.archived,
                        ..Flags::default()
                    };
                    let carry =
                        |id: String| -> Job { Box::new(move |store, then| store.set_flags(&id, carried, then)) };
                    // Told after them, so whoever reads the other side next finds them moved.
                    store.all(
                        under.into_iter().map(read).chain(away.into_iter().map(carry)).collect(),
                        then,
                    );
                }
                Ok(None) => then(store, false),
                Err(e) => {
                    store.fail(here, e);
                    then(store, false);
                }
            }
        });
    }

    /// Every row held, on either side.
    fn rows(&self) -> impl Iterator<Item = &SessionIndexItem> {
        self.sessions.iter().chain(self.settled.iter().flatten())
    }

    /// `parent`'s hidden children on other machines, which a settle or delete
    /// on its own cannot reach: none where its server keeps them, a bot's
    /// task's outliving it. A server too old to say is read as not keeping them.
    fn children_elsewhere(&mut self, parent: &str, next: impl FnOnce(&mut Store, Vec<String>) + Send + 'static) {
        let home = self.server_of(parent).to_string();
        let away: Vec<String> = crew::hidden_children(self.rows(), parent)
            .into_iter()
            .filter(|c| server_of(&c.cwd) != home)
            .map(|c| c.session_id.clone())
            .collect();
        if away.is_empty() {
            return next(self, away);
        }
        let args = json!({ "sessionId": parent });
        self.call_server(home, "session_keeps_children", args, |store, reply| {
            let keeps = reply == Ok(Value::Bool(true));
            next(store, if keeps { Vec::new() } else { away });
        });
    }

    /// Every hidden session held under `parent`, at any depth.
    fn held_under(&self, parent: &str) -> Vec<String> {
        let mut seen = HashSet::from([parent.to_string()]);
        let (mut at, mut out) = (vec![parent.to_string()], Vec::new());
        while let Some(id) = at.pop() {
            for child in crew::hidden_children(self.rows(), &id) {
                if seen.insert(child.session_id.clone()) {
                    out.push(child.session_id.clone());
                    at.push(child.session_id.clone());
                }
            }
        }
        out
    }

    /// Cuts a spawned session loose from its parent, for good.
    pub fn detach(&mut self, id: &str) {
        let here = self.moves;
        let args = json!({ "sessionId": id });
        self.call(id, "detach_session", args, move |store, reply| {
            store.replaced(here, reply)
        });
    }

    /// Hands a task to `bot`'s chat, asked of the bot's own machine. A task
    /// elsewhere answers `null`, and its row follows on `session_changed`.
    pub fn attach(&mut self, id: &str, bot: &Bot) {
        let here = self.moves;
        let args = json!({ "sessionId": id, "bot": bot.id });
        let server = server_of(&bot.path).to_string();
        self.call_server(server, "attach_session", args, move |store, reply| {
            store.replaced(here, reply);
        });
    }

    fn replaced(&mut self, here: u64, reply: Reply) {
        match parse::<Row>(reply) {
            Ok(row) => row.into_iter().for_each(|row| self.apply(row)),
            Err(e) => self.fail(here, e),
        }
    }

    /// Renames a session. The server's `session_title` is what changes the row.
    pub fn rename(&mut self, id: &str, title: &str) {
        self.quietly(id, "rename_session", json!({ "sessionId": id, "title": title }));
    }

    /// Deletes a session, then every hidden child its server did not keep.
    pub fn delete(&mut self, id: &str, then: Then) {
        // Read now: another client may be told it is gone before this one hears back.
        let (home, here) = (self.server_of(id).to_string(), self.moves);
        // Marked ahead of the call: a session deleted mid-turn has its child
        // killed, and the status that says so lands before the answer.
        self.deleted.insert(id.into());
        let machine = Some(home.clone()).filter(|s| self.servers.is_cloud(s));
        // A stopped machine with nothing else on it goes whole, not woken to
        // delete one log first.
        let whole = machine
            .clone()
            .filter(|m| !self.servers.up(m) && self.kept_live(Some(id), m) == Some(false));
        let about = id.to_string();
        self.children_elsewhere(id, move |store, away| {
            if let Some(machine) = whole {
                store.retire(&machine, nobody());
                return store.went(&about, &home, away, then);
            }
            let args = json!({ "sessionId": about });
            store.call_server(home.clone(), "delete_session", args, move |store, reply| {
                if let Err(e) = reply {
                    // It can stop the child and then fail, and the status that
                    // said so was dropped. The index has it.
                    store.deleted.remove(&about);
                    store.statuses.remove(&about);
                    store.list_version += 1;
                    store.fail(here, e);
                    store.reread(&about, nobody());
                    return then(store, false);
                }
                store.went(&about, &home, away, then);
                if let Some(machine) = machine {
                    store.retire_if_done(&machine);
                }
            });
        });
    }

    fn went(&mut self, id: &str, home: &str, away: Vec<String>, then: Then) {
        let children: Vec<String> = crew::hidden_children(self.rows(), id)
            .into_iter()
            .filter(|c| server_of(&c.cwd) == home)
            .map(|c| c.session_id.clone())
            .collect();
        self.forget(id);
        // It goes with its parent, unless a bot's task left it running: the
        // server decided, so each is asked for.
        let home = home.to_string();
        let ask = |child: String| -> Job {
            let home = home.clone();
            Box::new(move |store, then| {
                let args = json!({ "sessionId": child });
                store.call_server(home, "session_index_item", args, move |store, reply| {
                    match parse::<Row>(reply) {
                        Ok(Some(kept)) => store.apply(kept),
                        Ok(None) => return store.delete(&child, then),
                        Err(e) => log::warn!("could not reread {child}: {e}"),
                    }
                    then(store, true);
                });
            })
        };
        let delete = |child: String| -> Job { Box::new(move |store, then| store.delete(&child, then)) };
        self.all(
            children
                .into_iter()
                .map(ask)
                .chain(away.into_iter().map(delete))
                .collect(),
            then,
        );
    }

    /// Deletes the worktree a session ran in and keeps the session. Started
    /// and not waited for: git can take a while over a large tree.
    pub fn remove_worktree(&mut self, id: &str, origin: Origin) {
        // The button outlives the first press, and a second removal is refused,
        // which would read as one that failed.
        let row = self.anywhere(id);
        if row.is_some_and(|i| i.worktree_name.is_none()) || self.acts.removing.contains(id) {
            return;
        }
        // The row may have moved by the time a refusal lands.
        let title = row.map(|i| i.title.clone()).unwrap_or_default();
        self.acts.removing.insert(id.into());
        let session = id.to_string();
        let args = json!({ "sessionId": id });
        self.call(id, "remove_session_worktree", args, move |store, reply| {
            // A task restored from an archive has a worktree again, to delete again.
            store.acts.removing.remove(&session);
            match parse::<SessionIndexItem>(reply) {
                Ok(row) => {
                    store.place(row);
                    // A killed child leaves no status of its own.
                    store.set_status(&session, SessionStatus::Idle);
                    store.ask(Effect::CleanedUp(session));
                }
                Err(why) => {
                    log::warn!("could not remove the worktree of {title}: {why}");
                    if origin != Origin::Tidy {
                        store.ask(Effect::CleanupFailed { session, title, why });
                    }
                }
            }
        });
    }

    /// Moves a bot to `to` in the sidebar. Drawn at once; a server that
    /// refuses is read again, which puts its bots back.
    pub fn move_bot(&mut self, bot: &str, to: usize) {
        for (server, places) in self.place_bot(bot, to) {
            let args = json!({ "places": places });
            self.call_server(server.clone(), "set_bot_order", args, move |store, reply| {
                if reply.is_err() {
                    store.read_from(&server, Read::Bots);
                }
            });
        }
    }

    /// Lets `bot` merge pull requests itself, or takes that back.
    pub fn set_auto_merge(&mut self, bot: &Bot, on: bool, then: Then) {
        let server = server_of(&bot.path).to_string();
        let args = json!({ "id": bot.id, "on": on });
        self.call_server(server.clone(), "set_bot_auto_merge", args, move |store, reply| {
            let went = reply.is_ok();
            match reply {
                Ok(_) => store.read_from(&server, Read::Bots),
                Err(e) => store.say(e),
            }
            then(store, went);
        });
    }

    /// Asks which sessions elsewhere `server` can message, for the `&` picker.
    /// One too old to answer reaches only itself, as far as anyone can tell.
    pub fn refresh_reachable(&mut self, server: &str) {
        if server == LOCAL {
            return;
        }
        let from = server.to_string();
        self.call_server(server.into(), "reachable_sessions", json!({}), move |store, reply| {
            if let Ok(ids) = parse(reply) {
                store.reachable.insert(from, ids);
            }
        });
    }

    /// Whether a stopped machine's kept list has a live session beside
    /// `except`. `None` where nothing was kept.
    fn kept_live(&self, except: Option<&str>, machine: &str) -> Option<bool> {
        let kept = self.servers.remotes.get(machine)?.kept.as_ref()?;
        let live = |i: &SessionIndexItem| !i.archived && Some(i.session_id.as_str()) != except;
        Some(kept.iter().any(live))
    }

    /// Deletes a cloud machine. A failure says so, since it would sit there unseen.
    fn retire(&mut self, machine: &str, then: Then) {
        if !self.acts.retiring.insert(machine.into()) {
            return then(self, true);
        }
        let id = machine.to_string();
        let args = json!({ "id": machine });
        self.call_server(LOCAL.into(), "drop_cloud_machine", args, move |store, reply| {
            store.acts.retiring.remove(&id);
            let went = reply.is_ok();
            if let Err(e) = reply {
                store.say(format!("Couldn't delete its cloud machine: {e}"));
            }
            then(store, went);
        });
    }

    /// Deletes `machine` once nothing live is left on it. Run on every settled
    /// row heard of, so one settled from the command line counts too.
    fn retire_if_done(&mut self, machine: &str) {
        if !self.servers.is_cloud(machine) || self.acts.retiring.contains(machine) || self.writing_to(machine) {
            return;
        }
        if !self.servers.up(machine) {
            if self.kept_live(None, machine) == Some(false) {
                self.retire(machine, nobody());
            }
            return;
        }
        let id = machine.to_string();
        let args = json!({ "archived": false });
        self.call_server(machine.into(), "list_session_index_items", args, move |store, reply| {
            let live = parse::<Vec<SessionIndexItem>>(reply);
            // A write that started meanwhile would lose its reply with the connection.
            if !store.writing_to(&id) && live.is_ok_and(|live| live.iter().all(|i| i.archived)) {
                store.retire(&id, nobody());
            }
        });
    }

    /// Whether a flag write is still out to `machine`, putting the check off
    /// until it answers: it says `session_changed` before it does, and
    /// deleting it then turns a settle that landed into an error.
    /// Nor may the copy its task is read from afterwards still be on its way.
    fn writing_to(&mut self, machine: &str) -> bool {
        let writing = self.acts.writes.contains_key(machine) || self.cloud.keeping(|id| self.servers.of(id) == machine);
        if writing {
            self.acts.deferred.insert(machine.into());
        }
        writing
    }

    /// A copy of one of `machine`'s tasks is made, or will not be.
    pub(crate) fn kept_whole(&mut self, machine: &str) {
        if self.acts.deferred.remove(machine) {
            self.retire_if_done(machine);
        }
    }

    /// One write to `machine` answered, failed ones too: a reply lost with the
    /// connection can still have settled the session.
    fn flags_written(&mut self, machine: &str) {
        if let Some(left) = self.acts.writes.get_mut(machine).filter(|n| **n > 1) {
            *left -= 1;
            return;
        }
        self.acts.writes.remove(machine);
        if self.acts.deferred.remove(machine) {
            self.retire_if_done(machine);
        }
    }
}

#[cfg(test)]
mod tests;
