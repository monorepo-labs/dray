//! Who each agent CLI is signed in as, and the two writes that move it
//! (`hooks/useAgentAccounts.ts`).
//!
//! A screen names its own reading with an id, opens it when it comes up and
//! shuts it when it goes, as mounting and unmounting the hook does.

use std::collections::HashMap;
use std::sync::Arc;

use rune::Tx;
use ui_base::dray_core::harness::Harness;
use ui_base::{App, error_text, json};

use crate::machines::call;
use crate::wire::list;
use crate::{AgentAccounts, AuthOption, SignInAgent};

/// What a reading draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Accounts {
    /// None until something has been read for this server and directory.
    pub agents: Option<Arc<Vec<AgentAccounts>>>,
    pub busy: bool,
    pub error: Option<String>,
}

/// The server and the directory the agents are asked in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Asked {
    server: String,
    cwd: String,
}

#[derive(Default)]
struct Reading {
    asked: Asked,
    /// The read that owns the rows: a late one from another directory must not
    /// draw its accounts under this one's.
    current: u64,
    unread: Option<String>,
    /// Why the last write was refused, apart from `unread`: every write reads the
    /// rows again after it, and that read landing must not take the reason away.
    refused: Option<String>,
    shown: Accounts,
}

impl Reading {
    fn settle(&mut self) {
        self.shown.error = self.refused.as_ref().or(self.unread.as_ref()).cloned();
    }
}

#[derive(Default)]
struct Ways {
    asked: Option<(Harness, Option<String>, String)>,
    options: Vec<AuthOption>,
}

#[derive(Default)]
struct State {
    /// The last good answer to each, with which read it came from. The newest
    /// issued wins, whichever screen asked.
    kept: HashMap<Asked, (u64, Arc<Vec<AgentAccounts>>)>,
    issued: u64,
    open: HashMap<String, Reading>,
    ways: HashMap<String, Ways>,
}

/// Starts reading `server`'s accounts as `id`, or moves a reading there. The
/// last answer is drawn meanwhile. `cwd` is the session's, since a CLI reads its
/// config from where it runs.
pub fn open(app: &mut App, id: &str, server: &str, cwd: &str) {
    let asked = Asked {
        server: server.into(),
        cwd: cwd.into(),
    };
    let state = app.part_mut::<State>();
    let kept = state.kept.get(&asked).map(|(_, agents)| agents.clone());
    let reading = state.open.entry(id.into()).or_default();
    if reading.current != 0 && reading.asked == asked {
        return;
    }
    reading.asked = asked.clone();
    reading.shown.agents = kept;
    reading.refused = None;
    reading.settle();
    load(app, id, asked, |_, _| ());
}

/// Forgets `id`. A read it left running is still kept for the next one.
pub fn shut(app: &mut App, id: &str) {
    let state = app.part_mut::<State>();
    state.open.remove(id);
    state.ways.remove(id);
}

/// What `id` draws.
pub fn shown<'a>(app: &'a App, id: &str) -> Option<&'a Accounts> {
    Some(&app.part::<State>()?.open.get(id)?.shown)
}

/// The rows again on the window's return, which answers no refusal: the reader
/// may have left only to copy the key whole.
pub fn reread(app: &mut App, id: &str) {
    if let Some(asked) = asked(app, id) {
        load(app, id, asked, |_, _| ());
    }
}

/// Reads them again: Refresh, the form's back arrow.
pub fn refresh(app: &mut App, id: &str) {
    refresh_then(app, id, |_, _| ());
}

/// [`refresh`], then `then` once it has been answered, well or not.
pub fn refresh_then(app: &mut App, id: &str, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    if let Some(asked) = asked(app, id) {
        if let Some(reading) = app.part_mut::<State>().open.get_mut(id) {
            reading.refused = None;
            reading.settle();
        }
        load(app, id, asked, then);
    }
}

fn asked(app: &mut App, id: &str) -> Option<Asked> {
    app.part_mut::<State>().open.get(id).map(|r| r.asked.clone())
}

fn load(app: &mut App, id: &str, asked: Asked, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let state = app.part_mut::<State>();
    state.issued += 1;
    let issued = state.issued;
    if let Some(reading) = state.open.get_mut(id) {
        reading.current = issued;
        reading.shown.busy = true;
    }
    let (id, args, server) = (id.to_string(), json!({ "cwd": asked.cwd }), asked.server.clone());
    call(app, &server, "agent_accounts", args, move |app, reply, tx| {
        let state = app.part_mut::<State>();
        let read = reply
            .map(|agents| Arc::new(list::<AgentAccounts>(agents)))
            .map_err(|e| error_text(&e));
        if let Ok(agents) = &read
            && state.kept.get(&asked).is_none_or(|(at, _)| *at < issued)
        {
            state.kept.insert(asked, (issued, agents.clone()));
        }
        if let Some(reading) = state.open.get_mut(&id).filter(|r| r.current == issued) {
            reading.shown.busy = false;
            match read {
                Ok(agents) => {
                    reading.shown.agents = Some(agents);
                    reading.unread = None;
                }
                // The rows stay: they were true a moment ago and may still be.
                Err(e) => reading.unread = Some(e),
            }
            reading.settle();
        }
        then(app, tx);
    });
}

/// Asks `server` which of the agents a dialog can sign in are signed out there,
/// drawing on nothing kept. `then` hears none where it can't say.
pub fn signed_out(app: &mut App, server: &str, then: impl FnOnce(&mut App, Vec<Harness>, &mut Tx) + Send + 'static) {
    call(
        app,
        server,
        "agent_accounts",
        json!({ "cwd": "" }),
        move |app, reply, tx| {
            let agents = reply.map(list::<AgentAccounts>).unwrap_or_default();
            let out = agents.iter().filter(|a| a.signed_out()).map(|a| a.harness);
            let out = out.filter(|h| SignInAgent::of(*h).is_some()).collect();
            then(app, out, tx);
        },
    );
}

/// Saves a key into the agent's own store, then reads again. `done` hears
/// whether it took, so a form closes only on success and a refused key stays in
/// its field.
pub fn add(
    app: &mut App,
    id: &str,
    harness: Harness,
    provider: Option<&str>,
    auth: &str,
    key: Option<&str>,
    done: impl FnOnce(&mut App, bool, &mut Tx) + Send + 'static,
) {
    let args = json!({ "harness": harness, "provider": provider, "auth": auth, "key": key });
    write(app, id, "add_agent_account", args, done);
}

/// Signs `harness` out of `provider`, then reads again.
pub fn sign_out(app: &mut App, id: &str, harness: Harness, provider: Option<&str>) {
    let args = json!({ "harness": harness, "provider": provider });
    write(app, id, "sign_out_agent", args, |_, _, _| ());
}

fn write(
    app: &mut App,
    id: &str,
    cmd: &'static str,
    args: ui_base::Value,
    done: impl FnOnce(&mut App, bool, &mut Tx) + Send + 'static,
) {
    let Some(asked) = asked(app, id) else { return };
    if let Some(reading) = app.part_mut::<State>().open.get_mut(id) {
        reading.refused = None;
        reading.settle();
        reading.shown.busy = true;
    }
    let (id, server) = (id.to_string(), asked.server.clone());
    call(app, &server, cmd, args, move |app, reply, tx| {
        let took = reply.is_ok();
        // The page may have been opened again on another server meanwhile.
        if self::asked(app, &id).is_some_and(|now| now.server != asked.server) {
            return done(app, took, tx);
        }
        if let Some(reading) = app.part_mut::<State>().open.get_mut(&id) {
            reading.shown.busy = false;
            if let Err(e) = &reply {
                reading.refused = Some(error_text(e));
                reading.settle();
            }
        }
        // A refused write is read again too: the CLI may have cleared what was
        // there first.
        load(app, &id, asked, move |app, tx| done(app, took, tx));
    });
}

/// Asks for the ways into `harness`, or into one of its providers, for the
/// form of `id`. The old ones stay up until the new land. Pass no harness as the
/// form goes, or one opened again keeps the last answer and never asks.
pub fn want_options(app: &mut App, id: &str, server: &str, harness: Option<Harness>, provider: Option<&str>) {
    want_options_then(app, id, server, harness, provider, |_| ());
}

/// [`want_options`], then `then` once they are in, for a form whose pick depends
/// on them. Never called where nothing new was asked, or something else since.
pub fn want_options_then(
    app: &mut App,
    id: &str,
    server: &str,
    harness: Option<Harness>,
    provider: Option<&str>,
    then: impl FnOnce(&mut App) + Send + 'static,
) {
    let ways = app.part_mut::<State>().ways.entry(id.into()).or_default();
    let asked = harness.map(|h| (h, provider.map(str::to_string), server.to_string()));
    if ways.asked == asked {
        return;
    }
    let form = |asked: &Option<(Harness, _, _)>| asked.as_ref().map(|(harness, ..)| *harness);
    if form(&ways.asked) != form(&asked) {
        ways.options.clear();
    }
    ways.asked = asked.clone();
    let Some((harness, provider, server)) = asked.clone() else {
        return;
    };
    let id = id.to_string();
    let args = json!({ "harness": harness, "provider": provider });
    call(app, &server, "agent_auth_options", args, move |app, reply, _| {
        let ways = app.part_mut::<State>().ways.get_mut(&id);
        if let Some(ways) = ways.filter(|w| w.asked == asked) {
            ways.options = reply.map(list).unwrap_or_default();
            then(app);
        }
    });
}

/// The ways in [`want_options`] was last told, none until it has been.
pub fn options<'a>(app: &'a App, id: &str) -> &'a [AuthOption] {
    app.part::<State>()
        .and_then(|s| s.ways.get(id))
        .map_or(&[], |ways| &ways.options)
}
