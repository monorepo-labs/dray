//! Cloud for bots, as this dialog needs it: the plan, the machine, and moving a
//! bot between servers (`lib/cloudBots.ts`). `ui_cloud` takes this over
//! (PARTS.md, "cloud").

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rune::Tx;
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::App;
use ui_base::dray_core::bots::Bot;

use crate::State;
use crate::form::form;
use crate::server::{Failure, LOCAL, Then, call, call_newer, wake};

/// `/api/app/cloud/bots`, bar what no dialog here reads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudBots {
    pub price_cents: f64,
    /// `null` until a plan is bought.
    #[serde(default)]
    pub plan: Option<Value>,
}

/// How long a checkout is waited on, and how often it is asked after.
const CHECKOUT: Duration = Duration::from_secs(15 * 60);
const ASK_EVERY: Duration = Duration::from_secs(3);

/// Reads the account again. One that will not come keeps what was last read.
pub fn refresh(app: &mut App, tx: &mut Tx, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let args = json!({ "method": "GET", "path": "bots", "body": null });
    call(app, LOCAL, "cloud_api", args, tx, |app, reply, tx| {
        if let Some(read) = reply.ok().and_then(|v| serde_json::from_value(v).ok()) {
            app.part_mut::<State>().cloud = Some(read);
        }
        then(app, tx);
    });
}

fn has_plan(app: &App) -> bool {
    app.part::<State>()
        .and_then(|s| s.cloud.as_ref())
        .is_some_and(|c| c.plan.is_some())
}

/// The Cloud machine the reader's bots share, the plan bought first where
/// there is none. Kept on the form, so a retry uses it.
pub fn machine(app: &mut App, tx: &mut Tx, then: Then<String>) {
    if let Some(placed) = form(app).and_then(|f| f.placed.clone()) {
        return then(app, Ok(placed), tx);
    }
    if has_plan(app) {
        return start(app, tx, then);
    }
    subscribe(
        app,
        tx,
        Box::new(|app, bought, tx| match bought {
            Ok(true) => start(app, tx, then),
            // React prints the `Error` it throws, name and all.
            Ok(false) => then(app, Err(Failure::Said("Error: No plan yet.".into())), tx),
            Err(e) => then(app, Err(e), tx),
        }),
    );
}

fn start(app: &mut App, tx: &mut Tx, then: Then<String>) {
    let args = json!({ "repo": null, "org": null, "size": null, "kind": "bot", "task": null });
    call(app, LOCAL, "start_cloud_machine", args, tx, |app, reply, tx| {
        let on = reply.map(|id| id.as_str().unwrap_or_default().to_string());
        if let (Ok(on), Some(form)) = (&on, app.part_mut::<State>().form.as_mut()) {
            form.placed = Some(on.clone());
        }
        then(app, on.map_err(Failure::from), tx);
    });
}

/// Opens the checkout in the browser, then asks after the plan until it shows.
fn subscribe(app: &mut App, tx: &mut Tx, then: Then<bool>) {
    let args = json!({ "method": "POST", "path": "bots/checkout", "body": null });
    call(app, LOCAL, "cloud_api", args, tx, |app, reply, tx| match reply {
        Ok(checkout) => open_checkout(app, checkout["url"].as_str().unwrap_or_default(), tx, then),
        Err(e) => then(app, Err(e.into()), tx),
    });
}

/// Nothing is waited on where the page never opened.
fn open_checkout(app: &mut App, url: &str, tx: &mut Tx, then: Then<bool>) {
    let wait = |app: &mut App, tx: &mut Tx, then| ask_after(app, Instant::now() + CHECKOUT, tx, then);
    // Nothing runs a link's callback without a window, as in a test.
    if app.handle().is_none() {
        return wait(app, tx, then);
    }
    // Rune drops the callback of a link it refuses, so both ends hold `then`.
    let then = Rc::new(Cell::new(Some(then)));
    let after = then.clone();
    let opened = tx.open_url_then(url, move |app: &mut App, opened, tx| match (after.take(), opened) {
        (Some(then), Ok(())) => wait(app, tx, then),
        (Some(then), Err(e)) => then(app, Err(Failure::Said(e.to_string())), tx),
        (None, _) => {}
    });
    if let (Err(e), Some(then)) = (opened, then.take()) {
        then(app, Err(Failure::Said(e.to_string())), tx);
    }
}

fn ask_after(app: &mut App, until: Instant, tx: &mut Tx, then: Then<bool>) {
    refresh(app, tx, move |app, tx| {
        if has_plan(app) {
            return then(app, Ok(true), tx);
        }
        let Some(handle) = app.handle() else {
            return then(app, Ok(false), tx);
        };
        std::thread::spawn(move || {
            std::thread::sleep(ASK_EVERY);
            handle.update(move |app: &mut App, tx: &mut Tx| match Instant::now() < until {
                true => ask_after(app, until, tx, then),
                false => then(app, Ok(false), tx),
            });
        });
    });
}

/// A bot on its way from one server to another.
struct Move {
    id: String,
    from: String,
    to: String,
    then: Then<Bot>,
}

impl Move {
    fn failed(self, app: &mut App, why: Failure, tx: &mut Tx) {
        (self.then)(app, Err(why), tx);
    }
}

/// Moves `bot` to `to`: packed on its own server, carried by this app, made
/// anew there. The old one goes where it has no unsettled task, and otherwise
/// stays for them with its routines paused.
pub fn move_bot(app: &mut App, bot: &Bot, from: &str, to: &str, tx: &mut Tx, then: Then<Bot>) {
    let to = to.to_string();
    let m = Move {
        id: bot.id.clone(),
        from: from.into(),
        to: to.clone(),
        then,
    };
    // Both ends do work, so a sleeping machine on either is woken first.
    let woken = move |app: &mut App, up: Result<(), Failure>, tx: &mut Tx| match up {
        Ok(()) => wake(
            app,
            &to,
            tx,
            Box::new(|app, up, tx| match up {
                Ok(()) => pack(app, m, tx),
                Err(e) => m.failed(app, e, tx),
            }),
        ),
        Err(e) => m.failed(app, e, tx),
    };
    wake(app, from, tx, Box::new(woken));
}

fn pack(app: &mut App, m: Move, tx: &mut Tx) {
    let (from, args) = (m.from.clone(), json!({ "id": m.id }));
    call_newer(app, &from, "export_bot", args, tx, |app, reply, tx| match reply {
        Ok(packed) => carry(app, m, packed["path"].clone(), tx),
        Err(e) => m.failed(app, e, tx),
    });
}

fn carry(app: &mut App, m: Move, packed: Value, tx: &mut Tx) {
    let args = json!({ "from": m.from, "to": m.to, "path": packed });
    call(app, LOCAL, "carry_bot", args, tx, |app, reply, tx| match reply {
        Ok(landed) => unpack(app, m, packed, landed, tx),
        Err(e) => {
            drop_export(app, &m.from, packed, tx);
            m.failed(app, e.into(), tx);
        }
    });
}

fn unpack(app: &mut App, m: Move, packed: Value, landed: Value, tx: &mut Tx) {
    let (to, args) = (m.to.clone(), json!({ "path": landed }));
    call_newer(app, &to, "import_bot", args, tx, |app, reply, tx| {
        let made = reply.and_then(|bot| serde_json::from_value::<Bot>(bot).map_err(|e| Failure::Said(e.to_string())));
        match made {
            Ok(made) => leave(app, m, packed, made, tx),
            Err(e) => {
                drop_export(app, &m.to, landed, tx);
                drop_export(app, &m.from, packed, tx);
                m.failed(app, e, tx);
            }
        }
    });
}

fn leave(app: &mut App, m: Move, packed: Value, made: Bot, tx: &mut Tx) {
    let (from, args) = (m.from.clone(), json!({ "id": m.id, "export": packed }));
    call_newer(app, &from, "leave_bot", args, tx, |app, reply, tx| {
        (m.then)(app, reply.map(|_| made), tx);
    });
}

/// Clears a pack nobody will take. Whether it could says nothing to the reader.
fn drop_export(app: &mut App, server: &str, path: Value, tx: &mut Tx) {
    call(
        app,
        server,
        "drop_bot_export",
        json!({ "path": path }),
        tx,
        |_, _, _| {},
    );
}

/// Where the React app keeps each machine's sign-ins as last read in full: one
/// asleep answers nothing, and is no less signed in for it.
const KEPT: &str = "dray.cloudSignIns";

/// Who each agent on `server` is signed in as, `null` where signed out. A read
/// that fails answers what was last read in full, where there is one.
pub fn signed_in(
    app: &mut App,
    server: &str,
    tx: &mut Tx,
    then: impl FnOnce(&mut App, Value, &mut Tx) + Send + 'static,
) {
    let at = server.to_string();
    call(
        app,
        server,
        "agent_accounts",
        json!({ "cwd": "" }),
        tx,
        move |app, accounts, tx| {
            call(
                app,
                &at.clone(),
                "get_integrations",
                json!({}),
                tx,
                move |app, links, tx| {
                    let failed = accounts.is_err() || links.is_err();
                    let read = sign_ins(&accounts.unwrap_or_default(), &links.unwrap_or_default());
                    let mut kept = app.prefs.get(KEPT).cloned().unwrap_or_else(|| json!({}));
                    let signed = if !failed {
                        kept[&at] = read.clone();
                        app.prefs.set(KEPT, kept);
                        read
                    } else if kept[&at].is_object() {
                        kept[&at].take()
                    } else {
                        read
                    };
                    then(app, signed, tx);
                },
            );
        },
    );
}

fn sign_ins(agents: &Value, links: &Value) -> Value {
    let who = |harness: &str| {
        let agent = agents.as_array()?.iter().find(|a| a["harness"] == harness)?;
        let account = agent["accounts"]
            .as_array()?
            .iter()
            .find(|a| a["state"] == "logged_in")?;
        account["detail"].as_str().or(account["label"].as_str())
    };
    json!({
        "claude": who("claude_code"),
        "codex": who("codex"),
        "gh": links["github"]["userName"],
        "grok": who("grok"),
        "fx": who("fx"),
        "pi": who("pi"),
        "omp": who("omp"),
        "opencode": who("opencode"),
        "antigravity": who("antigravity"),
    })
}
