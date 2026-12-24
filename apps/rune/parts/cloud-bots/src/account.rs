//! The reader's Cloud for bots, read off the site through this machine's
//! sign-in (`lib/cloudBots.ts`), and who its machine is signed in as. Moves to
//! `crates/cloud` when that job takes the file.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::Tx;
use serde::{Deserialize, Serialize};
use ui_base::dray_core::bots::Bot;
use ui_base::store::time;
use ui_base::{App, Value, json};

use crate::agents;
use crate::machines::{HERE, On, call_newer, call_on};
use crate::state::Cloud;

/// One Dray-hosted machine all the reader's cloud bots share, on a monthly
/// plan bought from the app: the site's `/api/app/cloud/bots`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// Without it nothing can be bought.
    pub payments: bool,
    pub price_cents: u64,
    pub cents_per_hour: f64,
    /// What Buy hours offers, in dollars.
    pub credit_dollars: Vec<u64>,
    pub org: Option<Value>,
    pub plan: Option<Plan>,
    pub hours: Option<Hours>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub name: String,
    pub period_end: String,
    pub ends: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Hours {
    pub used: f64,
    pub included: f64,
    pub extra: f64,
}

/// Who each sign-in on a machine is signed in as, by its id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SignIns(pub BTreeMap<String, Option<String>>);

impl SignIns {
    pub fn who(&self, id: &str) -> Option<&str> {
        self.0.get(id)?.as_deref()
    }
}

pub type Land<T> = Result<T, String>;

fn site(
    app: &mut App,
    method: &str,
    path: &str,
    body: Value,
    land: impl FnOnce(&mut App, Land<Value>, &mut Tx) + Send + 'static,
) {
    let args = json!({ "method": method, "path": path, "body": body });
    call_on(app, None, "cloud_api", args, land);
}

/// Reads the account again, then says whether it holds a plan. A failed read
/// keeps what was last read.
pub fn refresh(app: &mut App, then: impl FnOnce(&mut App, bool, &mut Tx) + Send + 'static) {
    site(app, "GET", "bots", Value::Null, |app, reply, tx| {
        let read = reply.and_then(|v| serde_json::from_value::<Account>(v).map_err(|e| e.to_string()));
        let bought = read.as_ref().is_ok_and(|a| a.plan.is_some());
        let cloud = app.part_mut::<Cloud>();
        match read {
            Ok(account) => (cloud.account, cloud.error) = (Some(account), None),
            Err(e) => cloud.error = Some(e),
        }
        crate::state::settle(app, false);
        then(app, bought, tx);
    });
}

/// Opens the browser on the page the site answers with. `None` is a page it
/// had no need of.
fn open_page(reply: Land<Value>, tx: &mut Tx) -> Land<()> {
    match reply?["url"].as_str() {
        Some(url) => tx.open_url(url).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

/// How long after checkout opens the page goes on looking for the plan.
const CHECKOUT: Duration = Duration::from_secs(15 * 60);
const LOOK_EVERY: Duration = Duration::from_secs(3);

/// Opens the plan's checkout in the browser, then reads the account until the
/// plan shows.
pub fn subscribe(app: &mut App, done: impl FnOnce(&mut App, Land<()>, &mut Tx) + Send + 'static) {
    site(
        app,
        "POST",
        "bots/checkout",
        Value::Null,
        |app, reply, tx| match open_page(reply, tx) {
            Ok(()) => watch(app, Instant::now() + CHECKOUT, tx, done),
            Err(e) => done(app, Err(e), tx),
        },
    );
}

fn watch(app: &mut App, until: Instant, tx: &mut Tx, done: impl FnOnce(&mut App, Land<()>, &mut Tx) + Send + 'static) {
    if Instant::now() >= until {
        return done(app, Ok(()), tx);
    }
    refresh(app, move |app, bought, tx| {
        if bought {
            return done(app, Ok(()), tx);
        }
        // A snapshot has no clock to wait on.
        let Some(handle) = app.handle() else { return };
        std::thread::spawn(move || {
            std::thread::sleep(LOOK_EVERY);
            handle.update(move |app, tx| watch(app, until, tx, done));
        });
    });
}

/// A checkout for `dollars` of credit, spent once the plan's hours are used.
pub fn buy_hours(app: &mut App, dollars: u64, done: impl FnOnce(&mut App, Land<()>, &mut Tx) + Send + 'static) {
    let body = json!({ "dollars": dollars });
    site(app, "POST", "bots/credits", body, |app, reply, tx| {
        let opened = open_page(reply, tx);
        done(app, opened, tx);
    });
}

/// The payment portal: cancel the plan, change the card.
pub fn manage(app: &mut App, done: impl FnOnce(&mut App, Land<()>, &mut Tx) + Send + 'static) {
    site(app, "POST", "bots/manage", Value::Null, |app, reply, tx| {
        let opened = open_page(reply, tx);
        done(app, opened, tx);
    });
}

/// Makes the bots' machine the first time and wakes it after. Answers once it is connected.
pub fn start_machine(app: &mut App, done: impl FnOnce(&mut App, Land<Value>, &mut Tx) + Send + 'static) {
    let args = json!({ "repo": null, "org": null, "size": null, "kind": "bot", "task": null });
    call_on(app, None, "start_cloud_machine", args, done);
}

const KEPT: &str = "dray.cloudSignIns";

/// `server`'s sign-ins as last read in full, kept across launches: a machine
/// asleep answers nothing, and is no less signed in for it.
pub fn kept_sign_ins(app: &App, server: &str) -> Option<SignIns> {
    serde_json::from_value(app.prefs.get(KEPT)?.get(server)?.clone()).ok()
}

/// Who each agent on `server` is signed in as. A read that fails answers what
/// was last read in full, where there is one.
pub fn sign_ins(app: &mut App, server: &str, done: impl FnOnce(&mut App, SignIns, &mut Tx) + Send + 'static) {
    type Halves = (Option<Land<Value>>, Option<Land<Value>>);
    // Asked together: whichever lands second reads both.
    let halves = Arc::new(Mutex::new((Halves::default(), Some(done))));
    let ask = |app: &mut App, cmd, args, first: bool| {
        let (halves, id) = (halves.clone(), server.to_string());
        call_on(app, Some(server), cmd, args, move |app, reply, tx| {
            let both = {
                let mut held = halves.lock().unwrap_or_else(|e| e.into_inner());
                if first {
                    held.0.0 = Some(reply);
                } else {
                    held.0.1 = Some(reply);
                }
                match std::mem::take(&mut held.0) {
                    (Some(a), Some(b)) => held.1.take().map(|done| (a, b, done)),
                    half => {
                        held.0 = half;
                        None
                    }
                }
            };
            if let Some((accounts, trackers, done)) = both {
                let read = read_sign_ins(app, &id, accounts, trackers);
                done(app, read, tx);
            }
        });
    };
    ask(app, "agent_accounts", json!({ "cwd": "" }), true);
    ask(app, "get_integrations", json!({}), false);
}

fn read_sign_ins(app: &mut App, server: &str, accounts: Land<Value>, trackers: Land<Value>) -> SignIns {
    let failed = accounts.is_err() || trackers.is_err();
    let (accounts, trackers) = (accounts.unwrap_or_default(), trackers.unwrap_or_default());
    let who = |harness: &str| -> Option<String> {
        let of = accounts.as_array()?.iter().find(|a| a["harness"] == harness)?;
        let account = of["accounts"].as_array()?.iter().find(|a| a["state"] == "logged_in")?;
        let name = account["detail"].as_str().or_else(|| account["label"].as_str());
        name.map(Into::into)
    };
    let mut read: BTreeMap<_, _> = agents::all()
        .filter_map(|s| Some((s.id.to_string(), who(s.agent?.harness))))
        .collect();
    let github = trackers["github"]["userName"].as_str().map(Into::into);
    read.insert(agents::GITHUB.id.into(), github);
    let read = SignIns(read);
    if failed {
        return kept_sign_ins(app, server).unwrap_or(read);
    }
    let mut kept = app
        .prefs
        .get(KEPT)
        .cloned()
        .filter(Value::is_object)
        .unwrap_or(json!({}));
    kept[server] = json!(read);
    app.prefs.set(KEPT, kept);
    read
}

/// Runs `then` once `server` is up, waking it if it is asleep.
fn awake(app: &mut App, server: &str, then: impl FnOnce(&mut App, Land<()>, &mut Tx) + Send + 'static, tx: &mut Tx) {
    let asleep = app
        .part_mut::<Cloud>()
        .machine_by_id(server)
        .is_some_and(|m| m.asleep());
    if !asleep {
        return then(app, Ok(()), tx);
    }
    call_on(app, None, "resume_boat", json!({ "id": server }), |app, reply, tx| {
        then(app, reply.map(drop), tx);
    });
}

/// Moves `bot` from this machine to `to`: packed here, carried over, made anew
/// there. The old one is deleted where it has no unsettled task, and otherwise
/// stays for them with its routines paused.
pub fn move_bot(
    app: &mut App,
    bot: &Bot,
    to: &str,
    tx: &mut Tx,
    done: impl FnOnce(&mut App, Land<Bot>, &mut Tx) + Send + 'static,
) {
    let (id, to) = (bot.id.clone(), to.to_string());
    let drop_export = |app: &mut App, server: On, path: &str| {
        call_on(app, server, "drop_bot_export", json!({ "path": path }), |_, _, _| {});
    };
    let there = to.clone();
    let pack = move |app: &mut App, up: Land<()>, tx: &mut Tx| {
        if let Err(e) = up {
            return done(app, Err(e), tx);
        }
        call_newer(
            app,
            None,
            HERE,
            "export_bot",
            json!({ "id": id }),
            move |app, packed, tx| {
                let packed = match packed {
                    Ok(packed) => packed["path"].as_str().unwrap_or_default().to_string(),
                    Err(e) => return done(app, Err(e), tx),
                };
                let args = json!({ "from": "local", "to": to, "path": packed });
                call_on(app, None, "carry_bot", args, move |app, landed, tx| {
                    let landed = match landed {
                        Ok(landed) => landed.as_str().unwrap_or_default().to_string(),
                        Err(e) => {
                            drop_export(app, None, &packed);
                            return done(app, Err(e), tx);
                        }
                    };
                    let name = app.part_mut::<Cloud>().machine_by_id(&to).map(|m| m.name.clone());
                    let name = name.unwrap_or_else(|| to.clone());
                    let args = json!({ "path": landed });
                    let server = to.clone();
                    call_newer(app, Some(&server), &name, "import_bot", args, move |app, made, tx| {
                        let made = made.and_then(|v| serde_json::from_value::<Bot>(v).map_err(|e| e.to_string()));
                        let made = match made {
                            Ok(made) => made,
                            Err(e) => {
                                drop_export(app, Some(&to), &landed);
                                drop_export(app, None, &packed);
                                return done(app, Err(e), tx);
                            }
                        };
                        let args = json!({ "id": id, "export": packed });
                        call_newer(app, None, HERE, "leave_bot", args, move |app, left, tx| {
                            done(app, left.map(|_| made), tx);
                        });
                    });
                });
            },
        );
    };
    awake(app, &there, pack, tx);
}

/// `$12`, or `$12.50` where there are cents.
pub fn usd(cents: u64) -> String {
    match cents % 100 {
        0 => format!("${}", cents / 100),
        _ => format!("${}.{:02}", cents / 100, cents % 100),
    }
}

/// `1,204 h`: whole hours, rounded down.
pub fn hours_of(n: f64) -> String {
    let n = n.floor();
    let digits = format!("{:.0}", n.abs());
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    format!("{}{out} h", if n < 0.0 { "-" } else { "" })
}

/// `Jan 9`, on the reader's own calendar.
pub fn short_date(iso: &str) -> String {
    let at = chrono::DateTime::from_timestamp_millis(time::millis(iso)).unwrap_or_default();
    at.with_timezone(&chrono::Local).format("%b %-d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_shows_cents_only_where_there_are_some() {
        assert_eq!(usd(1200), "$12");
        assert_eq!(usd(1250), "$12.50");
        assert_eq!(usd(1205), "$12.05");
        assert_eq!(usd(0), "$0");
    }

    #[test]
    fn hours_round_down_and_take_commas() {
        assert_eq!(hours_of(42.9), "42 h");
        assert_eq!(hours_of(0.0), "0 h");
        assert_eq!(hours_of(1000.0), "1,000 h");
        assert_eq!(hours_of(1_234_567.8), "1,234,567 h");
        assert_eq!(hours_of(-0.5), "-1 h");
    }

    #[test]
    fn a_date_is_its_month_and_day() {
        assert_eq!(short_date("2026-01-09T12:00:00Z"), "Jan 9");
    }
}
