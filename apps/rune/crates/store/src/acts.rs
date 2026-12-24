//! What the reader does to a task: settle, pin, set aside, rename, fork,
//! hand over, delete (the index half of `useSessions.ts`).
//!
//! An action answers with [`Effect`]s, and carrying out an [`Ask`] answers
//! with more. A row is replaced from what the server sent back and never from
//! what was asked, so a failed write leaves the list as the disk has it.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dray_core::bots::Bot;
use dray_core::store::{SessionIndexItem, SessionSnapshot, SessionStatus};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::path::{LOCAL, server_of};
use crate::{Read, Store, crew};

/// A command's answer, or the server's sentence for why not.
pub type Reply = Result<Value, String>;

type Next = Box<dyn FnOnce(&mut Store, Reply) -> Vec<Effect> + Send>;

/// What to do after a wait, judged by how things stand then.
type Late = Box<dyn FnOnce(&mut Store) -> Vec<Effect> + Send>;

/// One command to send, and what its answer means.
pub struct Ask {
    /// The machine that answers it. Paths in `args` go out as the app keys
    /// them, so whoever sends to another machine spells them for it.
    pub server: String,
    pub cmd: &'static str,
    pub args: Value,
    then: Next,
}

impl Ask {
    /// Folds the reply in, and answers what is left to do.
    pub fn answer(self, store: &mut Store, reply: Reply) -> Vec<Effect> {
        (self.then)(store, reply)
    }
}

/// Something an action needs done outside the store.
pub enum Effect {
    Ask(Ask),
    Read(Read),
    /// Runs again after a wait.
    Later(Duration, Late),
    /// Select this session.
    Open(String),
    /// Go back to the new task, if this session is on screen.
    Leave(String),
    /// A failure to show, wherever the reader is.
    Fail(String),
    /// A failure to show only while the reader is still where they asked: an
    /// error follows them into another task otherwise.
    FailHere(String),
    /// A worktree the reader was told is gone is not.
    CleanupFailed {
        session: String,
        title: String,
        reason: String,
    },
    /// Remember this between launches.
    Keep(&'static str, Value),
    /// What follows counts as asked now: a child's failure is said even where
    /// the reader left its parent, or its own delete took them off it.
    Anew,
    /// Whether the action landed: what to navigate or celebrate on. Said once per action.
    Done(bool),
    /// Whoever runs this hears nothing until [`Effect::Release`] of the same
    /// number, which another action may carry: the write waits its turn behind one.
    Hold(u64),
    Release(u64, bool),
}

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
    /// Dray itself, over a tree that was already missing.
    Tidy,
}

pub(crate) fn ask(
    server: &str,
    cmd: &'static str,
    args: Value,
    then: impl FnOnce(&mut Store, Reply) -> Vec<Effect> + Send + 'static,
) -> Effect {
    Effect::Ask(Ask {
        server: server.into(),
        cmd,
        args,
        then: Box::new(then),
    })
}

fn parsed<T: DeserializeOwned>(reply: Reply) -> Result<T, String> {
    serde_json::from_value(reply?).map_err(|e| e.to_string())
}

/// A row back from a write, `None` where the server knows no such session.
type Row = Option<SessionIndexItem>;

type Rest = Box<dyn FnOnce(&mut Store) -> Vec<Effect> + Send>;

/// How many asks are still out, and what waits on the last of them.
type Join = Arc<Mutex<(usize, Option<Rest>)>>;

/// Carries `effects` out, and `rest` once every ask in them, and every one those
/// lead to, has answered. Their own `Done`s are dropped: `rest` speaks for them.
fn joined(
    store: &mut Store,
    effects: Vec<Effect>,
    rest: impl FnOnce(&mut Store) -> Vec<Effect> + Send + 'static,
) -> Vec<Effect> {
    let join: Join = Arc::new(Mutex::new((1, Some(Box::new(rest)))));
    let mut out = counted(effects, &join);
    out.extend(answered(store, &join));
    out
}

fn counted(effects: Vec<Effect>, join: &Join) -> Vec<Effect> {
    let count = |effect| {
        let Effect::Ask(Ask {
            server,
            cmd,
            args,
            then,
        }) = effect
        else {
            return effect;
        };
        join.lock().expect("never poisoned").0 += 1;
        let join = join.clone();
        ask(&server, cmd, args, move |store, reply| {
            let mut out = counted(then(store, reply), &join);
            out.extend(answered(store, &join));
            out
        })
    };
    let kept = effects.into_iter().filter(|e| !matches!(e, Effect::Done(_)));
    kept.map(count).collect()
}

fn answered(store: &mut Store, join: &Join) -> Vec<Effect> {
    let mut left = join.lock().expect("never poisoned");
    left.0 -= 1;
    let rest = if left.0 == 0 { left.1.take() } else { None };
    drop(left);
    rest.map_or_else(Vec::new, |rest| rest(store))
}

impl Store {
    /// Sends a write whose failure costs nothing worth saying.
    pub(crate) fn quietly(&self, id: &str, cmd: &'static str, args: Value) -> Effect {
        ask(self.server_of(id), cmd, args, move |_, reply| {
            reply.err().into_iter().for_each(|e| log::warn!("{cmd}: {e}"));
            Vec::new()
        })
    }

    /// Reads one row again and files it.
    pub(crate) fn reread(&self, id: &str) -> Effect {
        let asked = self.asked();
        let about = id.to_string();
        ask(
            self.server_of(id),
            "session_index_item",
            json!({ "sessionId": id }),
            move |store, reply| match parsed::<Row>(reply) {
                Ok(Some(row)) if !store.moved_since(&about, asked) => store.apply(store.retitled(row, asked)),
                Ok(_) => Vec::new(),
                Err(e) => {
                    log::warn!("could not reread {about}: {e}");
                    Vec::new()
                }
            },
        )
    }

    /// Writes a session's flags, and carries a settle on to its hidden children.
    pub fn set_flags(&mut self, id: &str, flags: Flags) -> Vec<Effect> {
        let server = self.server_of(id).to_string();
        let (up, cloud) = (self.up(&server), self.is_cloud(&server));
        if flags.archived == Some(true) && !up {
            // Only its own server can stop the child, so the task is stuck there.
            if !cloud {
                let name = self.server(&server).map_or(server.as_str(), |s| &s.name);
                let why = format!(
                    "{name} isn't connected, so this task can't be settled there. To clear its tasks from here, remove {name} in Settings → Servers."
                );
                return vec![Effect::FailHere(why), Effect::Done(false)];
            }
            // Its machine goes with it, so a stopped one is not woken to write
            // a flag it is about to lose.
            if self.kept_live(Some(id), &server) == Some(false) {
                return self.retire(&server, |_, gone| vec![Effect::Done(gone)]);
            }
        }
        let id = id.to_string();
        if flags.archived.is_none() {
            return self.write_flags(id, flags, Vec::new());
        }
        // Asked before the write, while the parent's server can still say.
        self.children_elsewhere(&id.clone(), move |store, away| store.write_flags(id, flags, away))
    }

    fn write_flags(&mut self, id: String, flags: Flags, away: Vec<String>) -> Vec<Effect> {
        let server = self.server_of(&id).to_string();
        let machine = Some(server.clone()).filter(|s| self.is_cloud(s));
        if let Some(machine) = &machine {
            *self.index.cloud.writes.entry(machine.clone()).or_default() += 1;
        }
        let args = json!({
            "sessionId": id, "archived": flags.archived, "pinned": flags.pinned,
            "hidden": flags.hidden, "aside": flags.aside,
        });
        vec![ask(&server, "set_session_flags", args, move |store, reply| {
            let mut out = machine.map_or_else(Vec::new, |m| store.flags_written(&m));
            match parsed::<Row>(reply) {
                Ok(Some(row)) => {
                    out.extend(store.apply(row));
                    // The server walked the whole tree and decided. This list
                    // may not hold all of it, so each child is read back.
                    let mut under = if flags.archived.is_some() {
                        store.reread_children(&id)
                    } else {
                        Vec::new()
                    };
                    let carried = Flags {
                        archived: flags.archived,
                        ..Flags::default()
                    };
                    for child in away {
                        under.extend(store.set_flags(&child, carried));
                    }
                    out.push(Effect::Anew);
                    // Said after them, so whoever reads the other side next finds them moved.
                    out.extend(joined(store, under, |_| vec![Effect::Done(true)]));
                }
                Ok(None) => out.push(Effect::Done(false)),
                Err(e) => out.extend([Effect::FailHere(e), Effect::Done(false)]),
            }
            out
        })]
    }

    /// `parent`'s hidden children on other machines, which a settle or delete
    /// on its own cannot reach: none where its server keeps them, a bot's
    /// task's outliving it. A server too old to say is read as not keeping them.
    fn children_elsewhere(
        &mut self,
        parent: &str,
        next: impl FnOnce(&mut Store, Vec<String>) -> Vec<Effect> + Send + 'static,
    ) -> Vec<Effect> {
        let home = self.server_of(parent);
        let away: Vec<String> = crew::hidden_children(self.rows(), parent)
            .into_iter()
            .filter(|c| server_of(&c.cwd) != home)
            .map(|c| c.session_id.clone())
            .collect();
        if away.is_empty() {
            return next(self, away);
        }
        let args = json!({ "sessionId": parent });
        vec![ask(home, "session_keeps_children", args, |store, reply| {
            let keeps = reply == Ok(Value::Bool(true));
            next(store, if keeps { Vec::new() } else { away })
        })]
    }

    /// Every hidden session held under `parent`, read back after a settle there.
    fn reread_children(&self, parent: &str) -> Vec<Effect> {
        let mut seen = HashSet::from([parent.to_string()]);
        let mut at = vec![parent.to_string()];
        let mut out = Vec::new();
        while let Some(id) = at.pop() {
            for child in crew::hidden_children(self.rows(), &id) {
                if seen.insert(child.session_id.clone()) {
                    out.push(self.reread(&child.session_id));
                    at.push(child.session_id.clone());
                }
            }
        }
        out
    }

    /// Cuts a spawned session loose from its parent, for good.
    pub fn detach(&mut self, id: &str) -> Vec<Effect> {
        let about = id.to_string();
        vec![ask(
            self.server_of(id),
            "detach_session",
            json!({ "sessionId": id }),
            move |store, reply| store.replaced(&about, reply),
        )]
    }

    /// Hands a task to `bot`'s chat, asked of the bot's own machine. A task
    /// elsewhere answers `null`, and its row follows on `session_changed`.
    pub fn attach(&mut self, id: &str, bot: &Bot) -> Vec<Effect> {
        let about = id.to_string();
        vec![ask(
            server_of(&bot.path),
            "attach_session",
            json!({ "sessionId": id, "bot": bot.id }),
            move |store, reply| store.replaced(&about, reply),
        )]
    }

    fn replaced(&mut self, id: &str, reply: Reply) -> Vec<Effect> {
        match parsed::<Row>(reply) {
            Ok(row) => {
                if let Some(row) = row {
                    self.patch(id, |i| *i = row.clone());
                    self.list_version += 1;
                }
                Vec::new()
            }
            Err(e) => vec![Effect::FailHere(e)],
        }
    }

    /// Renames a session. The server's `session_title` is what changes the row.
    pub fn rename(&mut self, id: &str, title: &str) -> Vec<Effect> {
        vec![self.quietly(id, "rename_session", json!({ "sessionId": id, "title": title }))]
    }

    /// Unlinks an issue, by the tracker's own id for it.
    pub fn unlink_issue(&mut self, id: &str, key: &str) -> Vec<Effect> {
        let about = id.to_string();
        let args = json!({ "sessionId": id, "key": key });
        vec![ask(self.server_of(id), "unlink_issue", args, move |store, reply| {
            match reply {
                Ok(issues) => store.land_issues(&about, issues),
                Err(e) => return vec![Effect::FailHere(e)],
            }
            Vec::new()
        })]
    }

    /// Copies a session onto a new id and opens the copy. Nothing spawns: the
    /// agent's own fork waits for the first send.
    pub fn fork(&mut self, id: &str, worktree: bool) -> Vec<Effect> {
        let fork = uuid::Uuid::new_v4().to_string();
        let args = json!({ "sessionId": id, "forkId": fork, "worktree": worktree });
        vec![ask(
            self.server_of(id),
            "fork_session",
            args,
            |store, reply| match parsed::<SessionSnapshot>(reply) {
                Ok(snapshot) => {
                    let id = snapshot.index_item.session_id.clone();
                    store.place(snapshot.index_item.clone());
                    store.open(&id).land(snapshot);
                    vec![Effect::Open(id)]
                }
                Err(e) => vec![Effect::FailHere(e)],
            },
        )]
    }

    /// Deletes a session, then every hidden child its server did not keep.
    pub fn delete(&mut self, id: &str) -> Vec<Effect> {
        // Read now: another client may be told it is gone before this one hears back.
        let home = self.server_of(id).to_string();
        // Marked ahead of the call: a session deleted mid-turn has its child
        // killed, and the status that says so lands before the answer.
        self.index.deleted.insert(id.into());
        let machine = Some(home.clone()).filter(|s| self.is_cloud(s));
        // A stopped machine with nothing else on it goes whole, not woken to
        // delete one log first.
        let whole = machine
            .clone()
            .filter(|m| !self.up(m) && self.kept_live(Some(id), m) == Some(false));
        let id = id.to_string();
        self.children_elsewhere(&id.clone(), move |store, away| {
            if let Some(machine) = whole {
                let mut out = store.retire(&machine, |_, _| Vec::new());
                out.extend(store.deleted(&id, &home, away));
                return out;
            }
            vec![ask(
                &home.clone(),
                "delete_session",
                json!({ "sessionId": id }),
                move |store, reply| {
                    if let Err(e) = reply {
                        // It can stop the child and then fail, and the status that
                        // said so was dropped. The index has it.
                        store.index.deleted.remove(&id);
                        store.statuses.remove(&id);
                        store.list_version += 1;
                        return vec![store.reread(&id), Effect::FailHere(e), Effect::Done(false)];
                    }
                    let mut out = machine.map_or_else(Vec::new, |m| store.retire_if_done(&m));
                    out.extend(store.deleted(&id, &home, away));
                    out
                },
            )]
        })
    }

    fn deleted(&mut self, id: &str, home: &str, away: Vec<String>) -> Vec<Effect> {
        let children: Vec<String> = crew::hidden_children(self.rows(), id)
            .into_iter()
            .filter(|c| server_of(&c.cwd) == home)
            .map(|c| c.session_id.clone())
            .collect();
        self.forget(id);
        // It goes with its parent, unless a bot's task left it running: the
        // server decided, so each is asked for.
        let asked = children.into_iter().map(|child| {
            let args = json!({ "sessionId": child });
            ask(home, "session_index_item", args, move |store, reply| {
                match parsed::<Row>(reply) {
                    Ok(Some(kept)) => store.apply(kept),
                    Ok(None) => store.delete(&child),
                    Err(_) => Vec::new(),
                }
            })
        });
        let mut under: Vec<Effect> = asked.collect();
        for child in away {
            under.extend(self.delete(&child));
        }
        let mut out = vec![Effect::Leave(id.into()), Effect::Anew];
        out.extend(joined(self, under, |_| vec![Effect::Done(true)]));
        out
    }

    /// Deletes the worktree a session ran in and keeps the session. Started
    /// and not waited for: git can take a while over a large tree.
    pub fn remove_worktree(&mut self, id: &str, origin: Origin) -> Vec<Effect> {
        // Claimed for good on success. The button outlives the first press,
        // and a second removal is refused, which would read as one that failed.
        if !self.index.removing.insert(id.into()) {
            return Vec::new();
        }
        // The row may have moved by the time a refusal lands.
        let title = self.session(id).map(|i| i.title.clone()).unwrap_or_default();
        let session = id.to_string();
        let args = json!({ "sessionId": id });
        vec![ask(
            self.server_of(id),
            "remove_session_worktree",
            args,
            move |store, reply| {
                match parsed::<SessionIndexItem>(reply) {
                    Ok(row) => {
                        store.patch(&session, |i| *i = row.clone());
                        // A killed child leaves no status of its own.
                        store.statuses.insert(session, SessionStatus::Idle);
                        store.list_version += 1;
                        Vec::new()
                    }
                    Err(reason) => {
                        store.index.removing.remove(&session);
                        if origin == Origin::Tidy {
                            return Vec::new();
                        }
                        vec![Effect::CleanupFailed { session, title, reason }]
                    }
                }
            },
        )]
    }

    /// Moves a bot to `to` in the sidebar. Drawn at once; a server that
    /// refuses is read again, which puts its bots back.
    pub fn move_bot(&mut self, bot: &str, to: usize) -> Vec<Effect> {
        let writes = self.place_bot(bot, to).into_iter();
        let write = |(server, places): (String, _)| {
            ask(
                &server.clone(),
                "set_bot_order",
                json!({ "places": places }),
                move |_, reply| reply.err().map(|_| refresh_bots(&server)).into_iter().collect(),
            )
        };
        writes.map(write).collect()
    }

    /// Lets `bot` merge pull requests itself, or takes that back.
    pub fn set_auto_merge(&mut self, bot: &Bot, on: bool) -> Vec<Effect> {
        let server = server_of(&bot.path).to_string();
        let args = json!({ "id": bot.id, "on": on });
        vec![ask(
            &server.clone(),
            "set_bot_auto_merge",
            args,
            move |_, reply| match reply {
                Ok(_) => vec![refresh_bots(&server), Effect::Done(true)],
                Err(e) => vec![Effect::Fail(e), Effect::Done(false)],
            },
        )]
    }

    /// Asks which sessions elsewhere `server` can message, for the `&` picker.
    /// One too old to answer reaches only itself, as far as anyone can tell.
    pub fn refresh_reachable(&mut self, server: &str) -> Vec<Effect> {
        if server == LOCAL {
            return Vec::new();
        }
        let from = server.to_string();
        vec![ask(server, "reachable_sessions", json!({}), move |store, reply| {
            if let Ok(ids) = parsed(reply) {
                store.reachable.insert(from, ids);
            }
            Vec::new()
        })]
    }

    fn is_cloud(&self, server: &str) -> bool {
        self.server(server).is_some_and(|s| s.cloud)
    }

    /// Whether a stopped machine's kept list has a live session beside
    /// `except`. `None` where nothing was kept.
    fn kept_live(&self, except: Option<&str>, machine: &str) -> Option<bool> {
        let kept = self.server(machine)?.kept.as_ref()?;
        Some(
            kept.iter()
                .any(|i| !i.archived && Some(i.session_id.as_str()) != except),
        )
    }

    /// Deletes a cloud machine. A failure says so, since it would sit there unseen.
    fn retire(
        &mut self,
        machine: &str,
        next: impl FnOnce(&mut Store, bool) -> Vec<Effect> + Send + 'static,
    ) -> Vec<Effect> {
        if !self.index.cloud.out.insert(machine.into()) {
            return next(self, true);
        }
        let id = machine.to_string();
        vec![ask(
            LOCAL,
            "drop_cloud_machine",
            json!({ "id": machine }),
            move |store, reply| {
                store.index.cloud.out.remove(&id);
                let mut out: Vec<Effect> = Vec::new();
                let gone = reply.is_ok();
                if let Err(e) = reply {
                    out.push(Effect::Fail(format!("Couldn't delete its cloud machine: {e}")));
                }
                out.extend(next(store, gone));
                out
            },
        )]
    }

    /// Deletes `machine` once nothing live is left on it. Run on every settled
    /// row heard of, so one settled from the command line counts too.
    pub(crate) fn retire_if_done(&mut self, machine: &str) -> Vec<Effect> {
        if !self.is_cloud(machine) || self.index.cloud.out.contains(machine) || self.writing_to(machine) {
            return Vec::new();
        }
        if !self.up(machine) {
            return match self.kept_live(None, machine) {
                Some(false) => self.retire(machine, |_, _| Vec::new()),
                _ => Vec::new(),
            };
        }
        let id = machine.to_string();
        let args = json!({ "archived": false });
        vec![ask(machine, "list_session_index_items", args, move |store, reply| {
            let live = parsed::<Vec<SessionIndexItem>>(reply);
            // A write that started meanwhile would lose its reply with the connection.
            if store.writing_to(&id) || !live.is_ok_and(|live| live.iter().all(|i| i.archived)) {
                return Vec::new();
            }
            store.retire(&id, |_, _| Vec::new())
        })]
    }

    /// Whether a flag write is still out to `machine`, putting the check off
    /// until it answers: it says `session_changed` before it does, and
    /// deleting it then turns a settle that landed into an error.
    fn writing_to(&mut self, machine: &str) -> bool {
        let writing = self.index.cloud.writes.contains_key(machine);
        if writing {
            self.index.cloud.deferred.insert(machine.into());
        }
        writing
    }

    /// One write to `machine` answered, failed ones too: a reply lost with the
    /// connection can still have settled the session.
    fn flags_written(&mut self, machine: &str) -> Vec<Effect> {
        let cloud = &mut self.index.cloud;
        if let Some(left) = cloud.writes.get_mut(machine).filter(|n| **n > 1) {
            *left -= 1;
            return Vec::new();
        }
        cloud.writes.remove(machine);
        if cloud.deferred.remove(machine) {
            return self.retire_if_done(machine);
        }
        Vec::new()
    }
}

/// Reads one machine's bots again.
fn refresh_bots(server: &str) -> Effect {
    let from = server.to_string();
    ask(server, "list_bots", json!({}), move |store, reply| {
        match reply {
            Ok(bots) => store.land_bots_of(&from, bots),
            Err(e) => store.bots_refused(&from, &e),
        }
        Vec::new()
    })
}

#[cfg(test)]
mod tests;
