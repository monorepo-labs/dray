//! Flags held for a session whose server is down: drawn over its row at once,
//! written there when it is back (`lib/heldFlags.ts`, `useSessions.ts`).

use chrono::Utc;
use dray_core::store::SessionIndexItem;
use rune::Tx;
use serde_json::Value;
use ui_machines::LOCAL;
use ui_machines::flags::{self, HeldFlag};
use ui_wire::Reply;

use crate::App;

/// What a held flag draws over, as the row's own server last had it.
#[derive(Clone)]
pub(crate) struct Under {
    aside: bool,
    pinned: bool,
    archived: bool,
    modified: String,
}

impl Under {
    fn of(item: &SessionIndexItem) -> Under {
        Under {
            aside: item.aside,
            pinned: item.pinned,
            archived: item.archived,
            modified: item.modified.clone(),
        }
    }

    fn onto(&self, item: &mut SessionIndexItem) {
        (item.aside, item.pinned, item.archived) = (self.aside, self.pinned, self.archived);
        item.modified.clone_from(&self.modified);
    }
}

impl App {
    /// Writes a session's flags: `archived`, `pinned`, `hidden`, `aside`. Set
    /// aside or brought back while its server is down, they are held here and
    /// answered with null. A settle never is, since it stops a child only that
    /// server can reach.
    pub fn write_flags(
        &mut self,
        id: &str,
        flags: Value,
        land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
    ) {
        self.machines.flags.note_write(id);
        let mut args = flags;
        args["sessionId"] = id.into();
        let aside = args["aside"].is_boolean();
        let holdable = aside && args["archived"].is_null() && args["hidden"].is_null();
        if holdable && self.out_of_reach(id) {
            return self.hold(args, move |app, reply| {
                app.soon(move |app, tx| land(app, reply.map(|_| Value::Null), tx))
            });
        }
        if !aside {
            return self.write_through(args, holdable, land);
        }
        // An older held flag is superseded, and must not land after this write.
        flags::unhold_flags(self, id, move |app, reply| match reply {
            Ok(_) => app.write_through(args, holdable, land),
            Err(e) => app.soon(move |app, tx| land(app, Err(e), tx)),
        });
    }

    fn write_through(
        &mut self,
        args: Value,
        holdable: bool,
        land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
    ) {
        let id = args["sessionId"].as_str().unwrap_or_default().to_string();
        let server = self.wire().server_of_session(&id);
        self.call_to(
            Some(&server),
            "set_session_flags",
            args.clone(),
            move |app, reply, tx| match reply {
                // Dropped between the check above and the call.
                Err(e) if holdable && app.out_of_reach(&id) => app.hold(args, move |app, held| {
                    app.soon(move |app, tx| land(app, held.map(|_| Value::Null).map_err(|_| e), tx))
                }),
                reply => land(app, reply, tx),
            },
        );
    }

    fn out_of_reach(&self, id: &str) -> bool {
        let server = self.wire().server_of_session(id);
        server != LOCAL && !self.machines.servers.connected(&server)
    }

    fn hold(&mut self, args: Value, done: impl FnOnce(&mut App, Reply) + Send + 'static) {
        let id = args["sessionId"].as_str().unwrap_or_default();
        let server = self.wire().server_of_session(id);
        let bot = flags::bot_server_of(&self.store.sessions, self.wire(), id);
        let what = (args["aside"] == true, args["pinned"].as_bool());
        flags::hold_flags(self, &server, id, what, bot, done);
    }

    /// Sends a message to a session something is held for. A held settle goes
    /// first: landing after the message, it would stop the turn that starts.
    pub(crate) fn send_past_hold(
        &mut self,
        server: &str,
        args: Value,
        was: HeldFlag,
        land: impl FnOnce(&mut App, Reply) + Send + 'static,
    ) {
        let (server, id, settles) = (server.to_string(), was.session_id.clone(), was.archived == Some(true));
        let sent = Utc::now();
        let send = move |app: &mut App| {
            app.call_to(Some(&server), "send_msg", args, move |app, reply, _| {
                let went = reply.is_ok();
                land(app, reply);
                if went && !settles {
                    flags::settle_after_send(app, was, sent);
                }
            });
        };
        if !settles {
            return send(self);
        }
        flags::unhold_flags(self, &id, move |app, reply| {
            if let Err(e) = reply {
                log::warn!("could not drop a held settle: {e}");
            }
            send(app);
        });
    }

    /// Draws each held flag over its row, and puts back what was under one that
    /// is held no more. The lists are read anew under it at any time.
    pub(crate) fn draw_held(&mut self) {
        let held = &self.machines.flags;
        if held.held.is_empty() && self.under.is_empty() {
            return;
        }
        let gone: Vec<String> = self.under.keys().filter(|id| held.of(id).is_none()).cloned().collect();
        for id in gone {
            if let Some(under) = self.under.remove(&id) {
                self.store.redraw(&id, |item| under.onto(item));
            }
        }
        for flag in &self.machines.flags.held {
            let Some(item) = self.store.anywhere(&flag.session_id) else {
                continue;
            };
            let over = Under::of(&self.machines.flags.over_one(item));
            let under = Under::of(item);
            if (over.aside, over.pinned, over.archived) != (under.aside, under.pinned, under.archived)
                || over.modified != under.modified
            {
                self.under.insert(flag.session_id.clone(), under);
                self.store.redraw(&flag.session_id, |item| over.onto(item));
            }
        }
    }
}

#[cfg(test)]
mod tests;
