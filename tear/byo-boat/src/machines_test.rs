//! A task machine's life after it starts: turns, settling, the app's
//! once-a-minute `watch`, wakes and drops, the provider's own stop, and the
//! provider going away. Every call is the app's own; the provider is the
//! app's fake and each machine's dray-serve is the stand-in.

use crate::world::{block_on, env, Snap, Trial};
use dray_core::byo_boat::{self, sandbox::Provider};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tear_host::{Choice, Failure, Host, HostCtx, Hosts, Test, TestInfo, World};

/// The bug `--plant-bug` turns on: `watch` passes leave settled machines.
pub const BUG: &str = "watch-skips-delete";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum Act {
    /// A task machine started and answering.
    Provision,
    /// A turn starts on machine `m`.
    Task { m: usize },
    /// Its turn ends and it has been idle `idle` seconds since.
    TurnEnds { m: usize, idle: u64 },
    /// Every session on it is settled.
    Settle { m: usize },
    /// One pass of the app's `watch`.
    Watch,
    /// `boat_wake`, the app waking a machine to show or send to it.
    Wake { m: usize },
    /// `boat_drop`, the app dropping a settled task's machine.
    Drop { m: usize },
    /// `byo_boat::delete`, the same by the machine's mark.
    Delete { m: usize },
    /// `byo_boat::stopped`, what a client that can't reach it is told.
    Stopped { m: usize },
    /// The provider's own idle stop, the backstop while this server is down.
    AutoStop { m: usize },
    /// `boat_wake` on a stopped machine, with a `watch` pass landing the
    /// moment the provider has it running again and before the wake returns:
    /// the minute's tick falling inside a wake.
    WakeMidWatch { m: usize },
    Outage,
    Restore,
}

impl Act {
    fn machine(&self) -> Option<usize> {
        match self {
            Act::Task { m }
            | Act::TurnEnds { m, .. }
            | Act::Settle { m }
            | Act::Wake { m }
            | Act::Drop { m }
            | Act::Delete { m }
            | Act::Stopped { m }
            | Act::AutoStop { m }
            | Act::WakeMidWatch { m } => Some(*m),
            Act::Provision | Act::Watch | Act::Outage | Act::Restore => None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Reply {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub err: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<Option<bool>>,
    /// The call was still waiting when the test stopped waiting for it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hung: bool,
}

impl Reply {
    fn of(r: Result<(), String>) -> Reply {
        Reply { ok: r.is_ok(), err: r.err(), stopped: None, hung: false }
    }
}

pub struct Run {
    pub t: Trial,
    pub last: Option<Act>,
    pub reply: Option<Reply>,
    /// The last step's actions and replies, where it was a round.
    pub round: Vec<(Act, Reply)>,
    pub bug: bool,
}

pub struct MachinesHost {
    pub p: Provider,
}

/// [`Act::WakeMidWatch`]: the wake runs until the provider has the sandbox
/// running again and the wake's next call for it is held; a whole `watch`
/// pass runs then; then the wake goes on.
async fn wake_mid_watch(t: &mut Trial, i: usize) -> Reply {
    let e = env();
    let m = t.machines[i].clone();
    if let Err(err) = t.ready_watch().await {
        return Reply::of(Err(err));
    }
    let held = e.proxy.held();
    tokio::pin!(held);
    held.as_mut().enable();
    e.proxy.hold_after_wake(&m.sandbox);
    let mut wake = tokio::spawn(byo_boat::boat_wake(m.row.clone()));
    let first = tokio::select! {
        r = &mut wake => Some(r),
        _ = &mut held => None,
        _ = tokio::time::sleep(Duration::from_secs(3)) => None,
    };
    if let Some(r) = first {
        e.proxy.release();
        return Reply::of(r.unwrap_or_else(|j| Err(j.to_string())));
    }
    let watched = t.run_watch().await;
    e.proxy.release();
    if let Err(err) = watched {
        wake.abort();
        return Reply::of(Err(format!("watch: {err}")));
    }
    match tokio::time::timeout(Duration::from_secs(5), &mut wake).await {
        Ok(r) => Reply::of(r.unwrap_or_else(|j| Err(j.to_string()))),
        Err(_) => {
            wake.abort();
            Reply { ok: false, err: Some("still waiting for the sandbox to run".into()), stopped: None, hung: true }
        }
    }
}

/// One action on the trial as it stands: anything but a provision, and a
/// `watch` only once [`Trial::ready_watch`] has placed the sentinel.
async fn perform(t: &Trial, a: &Act, bug: bool) -> Reply {
    let e = env();
    let m = |i: &usize| t.machines[*i].clone();
    match a {
        Act::Provision | Act::WakeMidWatch { .. } => Reply::of(Err("runs on its own, before a round".into())),
        Act::Task { m: i } => {
            e.standin.edit(&m(i).token, |s| {
                s.live = (s.live + 1).min(2);
                s.busy = true;
            });
            Reply::of(Ok(()))
        }
        Act::TurnEnds { m: i, idle } => {
            e.standin.edit(&m(i).token, |s| {
                s.busy = false;
                s.idle_seconds = *idle;
            });
            Reply::of(Ok(()))
        }
        Act::Settle { m: i } => {
            e.standin.edit(&m(i).token, |s| {
                s.settled += s.live;
                s.live = 0;
                s.busy = false;
            });
            Reply::of(Ok(()))
        }
        Act::Watch if bug => Reply::of(Ok(())),
        Act::Watch => Reply::of(t.run_watch().await),
        Act::Wake { m: i } => Reply::of(byo_boat::boat_wake(m(i).row).await),
        Act::Drop { m: i } => Reply::of(byo_boat::boat_drop(m(i).row).await),
        Act::Delete { m: i } => Reply::of(byo_boat::delete(&m(i).mark).await),
        Act::Stopped { m: i } => {
            let said = byo_boat::stopped(&m(i).mark).await;
            Reply { ok: true, err: None, stopped: Some(said), hung: false }
        }
        // Offered only while the provider is up.
        Act::AutoStop { m: i } => Reply::of(t.c.stop(&m(i).sandbox).await.map_err(|e| e.to_string())),
        Act::Outage => {
            e.proxy.outage(0);
            Reply::of(Ok(()))
        }
        Act::Restore => {
            e.proxy.restore();
            Reply::of(Ok(()))
        }
    }
}

impl Host for MachinesHost {
    type App = Run;
    type Action = Act;
    type Reply = Reply;
    type Snap = Value;

    fn open(&self, ctx: &HostCtx) -> Result<Run, Failure> {
        let t = block_on(Trial::open(self.p, true)).map_err(|e| Failure::assert("open", e))?;
        Ok(Run { t, last: None, reply: None, round: Vec::new(), bug: ctx.bug.as_deref() == Some(BUG) })
    }

    fn act(&self, run: &mut Run, a: Act, _ctx: &HostCtx) -> Result<Reply, Failure> {
        let bug = run.bug;
        let t = &mut run.t;
        t.before = t.snap.clone();
        let reply = block_on(async {
            match &a {
                Act::Provision => Reply::of(t.provision().await.map(drop)),
                Act::WakeMidWatch { m } => wake_mid_watch(t, *m).await,
                Act::Watch if !bug => Reply::of(t.watch_pass().await),
                _ => perform(t, &a, bug).await,
            }
        });
        t.snap = block_on(t.observe());
        run.last = Some(a);
        run.reply = Some(reply.clone());
        run.round.clear();
        Ok(reply)
    }

    /// Two or three actions at once, as the app's commands and its `watch`
    /// overlap for real. A round's provisions go first, one at a time (they
    /// are setup, not the code under test), and one `watch` pass at most
    /// runs, as the app runs one loop.
    fn round(&self, run: &mut Run, actions: Vec<Act>, ctx: &HostCtx) -> Result<Vec<Reply>, Failure> {
        if actions.len() == 1 {
            return Ok(vec![self.act(run, actions.into_iter().next().unwrap(), ctx)?]);
        }
        let bug = run.bug;
        let t = &mut run.t;
        t.before = t.snap.clone();
        // A provider never idle-stops a machine it is resuming, and one
        // stopped mid-wake leaves the wake polling to its six-minute limit,
        // so the provider's stop lands before a wake of the same machine.
        let stops_first = |a: &Act| match a {
            Act::AutoStop { m } => actions.iter().any(|b| matches!(b, Act::Wake { m: n } if n == m)),
            _ => false,
        };
        let replies = block_on(async {
            let mut early = Vec::new();
            for a in &actions {
                match a {
                    Act::Provision => early.push(Reply::of(t.provision().await.map(drop))),
                    Act::WakeMidWatch { m } => early.push(wake_mid_watch(t, *m).await),
                    a if stops_first(a) => early.push(perform(t, a, bug).await),
                    _ => {}
                }
            }
            if actions.contains(&Act::Watch) && !bug {
                t.ready_watch().await?;
            }
            let t: &Trial = t;
            let first_watch = actions.iter().position(|a| *a == Act::Watch);
            let jobs = actions.iter().enumerate().map(|(i, a)| async move {
                match a {
                    Act::Provision | Act::WakeMidWatch { .. } => None,
                    a if stops_first(a) => None,
                    Act::Watch if Some(i) != first_watch => Some(Reply::of(Ok(()))),
                    _ => Some(perform(t, a, bug).await),
                }
            });
            let ran = futures_util::future::join_all(jobs).await;
            let mut early = early.into_iter();
            Ok::<_, String>(ran.into_iter().map(|r| r.unwrap_or_else(|| early.next().unwrap())).collect::<Vec<_>>())
        })
        .map_err(|e| Failure::assert("round", e))?;
        t.snap = block_on(t.observe());
        run.last = None;
        run.reply = None;
        run.round = actions.into_iter().zip(replies.iter().cloned()).collect();
        Ok(replies)
    }

    fn observe(&self, run: &Run, _ctx: &HostCtx) -> Option<Value> {
        Some(json!({ "machines": run.t.machines, "snap": run.t.snap }))
    }

    fn close(&self, run: Run, _ctx: &HostCtx) {
        run.t.close();
    }
}

pub struct MachinesTest {
    pub p: Provider,
}

/// What one `watch` pass must leave behind, for every machine `touched` does
/// not rule out: in a round, a machine another action named may rightly differ.
fn watch_checks(t: &Trial, touched: impl Fn(usize) -> bool) -> Result<(), Failure> {
    let (before, after) = (&t.before, &t.snap);
    for (i, m) in t.machines.iter().enumerate() {
        if !before.rows.contains(&m.sandbox) || touched(i) {
            continue;
        }
        let s = before.sessions.get(&m.sandbox).cloned().unwrap_or_default();
        let (was, now) = (state(before, &m.sandbox), state(after, &m.sandbox));
        let kept = after.rows.contains(&m.sandbox);
        if was == "running" && s.live == 0 && s.settled > 0 && (kept || now != "gone") {
            return fail("watch-deletes-settled", format!("{}: every session settled, still {now}, row kept: {kept}", m.sandbox));
        }
        if was == "running" && s.live == 0 && s.settled == 0 && !s.busy && s.idle_seconds >= 600 && (kept || now != "gone") {
            return fail("watch-deletes-unused", format!("{}: never got a task and idle, still {now}", m.sandbox));
        }
        if was == "running" && s.live > 0 && !s.busy && s.idle_seconds >= 600 && now != "stopped" {
            return fail("watch-stops-idle", format!("{}: idle {}s, now {now}", m.sandbox, s.idle_seconds));
        }
        if was == "running" && s.busy && now != "running" {
            return fail("watch-keeps-busy", format!("{}: mid-turn, now {now}", m.sandbox));
        }
        if was == "stopped" && (now != "stopped" || !kept) {
            return fail("watch-leaves-stopped", format!("{}: was stopped, now {now}, row kept: {kept}", m.sandbox));
        }
    }
    Ok(())
}

fn state<'a>(snap: &'a Snap, sandbox: &str) -> &'a str {
    snap.boxes.get(sandbox).map_or("gone", String::as_str)
}

fn fail(name: &str, message: String) -> Result<(), Failure> {
    Err(Failure::assert(name, message))
}

impl Test for MachinesTest {
    type State = ();
    type Action = Act;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: format!("machines-{}", self.p.id()),
            description: Some(format!("{} task machines: turns, settle, watch, wake, drop, outages", self.p.label())),
            max_steps: Some(12),
            bug: Some(BUG.into()),
            services: None,
            hosts: vec!["byo".into()],
            concurrency: Some(2),
            allow_pending: None,
            processes: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("byo", MachinesHost { p: self.p })
    }

    fn state(&self) {}

    fn choices(&self, w: &World<'_, ()>) -> Vec<Choice<Act>> {
        let run = w.app::<Run>("byo");
        let t = &run.t;
        let mut out = vec![Choice::exact(Act::Watch).weight(3)];
        if t.machines.len() < 2 {
            out.push(Choice::exact(Act::Provision).weight(3));
        }
        out.push(if t.snap.outage { Choice::exact(Act::Restore).weight(2) } else { Choice::exact(Act::Outage) });
        for (i, m) in t.machines.iter().enumerate() {
            let has_row = t.snap.rows.contains(&m.sandbox);
            let st = state(&t.snap, &m.sandbox);
            let s = t.snap.sessions.get(&m.sandbox).cloned().unwrap_or_default();
            out.push(Choice::exact(Act::Stopped { m: i }));
            out.push(Choice::exact(Act::Delete { m: i }));
            if has_row {
                out.push(Choice::exact(Act::Wake { m: i }));
                out.push(Choice::exact(Act::Drop { m: i }));
            }
            if st == "running" {
                out.push(Choice::exact(Act::Task { m: i }).weight(2));
                if !t.snap.outage {
                    out.push(Choice::exact(Act::AutoStop { m: i }));
                }
                if s.live > 0 {
                    out.push(Choice::exact(Act::Settle { m: i }).weight(4));
                }
            }
            // Boat's stop keeps the disk alone, so its server starts again on
            // a wake with a fresh idle clock; the others keep the process.
            if st == "stopped" && has_row && !t.snap.outage && self.p != Provider::Boat {
                out.push(Choice::exact(Act::WakeMidWatch { m: i }).weight(3));
            }
            if s.busy {
                out.push(Choice::exact(Act::TurnEnds { m: i, idle: 700 }).weight(3));
                out.push(Choice::exact(Act::TurnEnds { m: i, idle: 30 }));
            }
        }
        out
    }

    fn act(&self, w: &mut World<'_, ()>, action: Act) -> Result<(), Failure> {
        w.send("byo", action);
        Ok(())
    }

    fn check(&self, w: &World<'_, ()>) -> Result<(), Failure> {
        let run = w.app::<Run>("byo");
        let t = &run.t;
        let (before, after) = (&t.before, &t.snap);
        for (id, st) in &after.boxes {
            if st != "gone" && !after.rows.contains(id) {
                return fail("no-orphan-sandbox", format!("sandbox {id} ({st}) is on the provider with no machine row here: nothing will ever stop or delete it"));
            }
        }
        let machine = |i: &usize| &t.machines[*i];
        // A round's replies, whatever order its actions ran in.
        let outage_in_round = before.outage || run.round.iter().any(|(a, _)| *a == Act::Outage);
        let deleted_by_other = |a: &Act, m: usize| {
            run.round.iter().any(|(b, _)| b != a && (*b == Act::Watch || matches!(b, Act::Drop { m: n } | Act::Delete { m: n } if *n == m)))
        };
        for (a, r) in &run.round {
            match a {
                Act::Drop { m } | Act::Delete { m } if r.ok && state(after, &machine(m).sandbox) != "gone" => {
                    return fail("round-delete-deletes", format!("{a:?} answered ok, {} still {}", machine(m).sandbox, state(after, &machine(m).sandbox)));
                }
                Act::Drop { m } if r.ok && after.rows.contains(&machine(m).sandbox) => {
                    return fail("drop-forgets", format!("{a:?} answered ok, its row is still here"));
                }
                // Unless another action in the round may have deleted it first.
                Act::Drop { m } if !r.ok && !outage_in_round && !deleted_by_other(a, *m) && state(after, &machine(m).sandbox) == "gone" && !after.rows.contains(&machine(m).sandbox) => {
                    return fail("drop-error-means-something-left", format!("{a:?} failed ({:?}) yet sandbox and row are both gone", r.err));
                }
                Act::Delete { .. } if !r.ok && !outage_in_round => {
                    return fail("delete-idempotent", format!("{a:?} failed with the provider up: {:?}", r.err));
                }
                // A wake answered ok is a machine the caller is about to use:
                // only the reader's own stop, drop or delete may take it back.
                Act::Wake { m } if r.ok => {
                    let undone = run.round.iter().any(|(b, _)| {
                        matches!(b, Act::AutoStop { m: n } | Act::Drop { m: n } | Act::Delete { m: n } if n == m)
                    });
                    let now = state(after, &machine(m).sandbox);
                    if !undone && now == "stopped" {
                        let with: Vec<String> = run.round.iter().map(|(b, _)| format!("{b:?}")).collect();
                        return fail("woken-stays-up", format!("{a:?} answered ok, but {} is {now} after the round [{}]", machine(m).sandbox, with.join(" | ")));
                    }
                }
                // A watch in a round answers for every machine no other
                // action in it named.
                Act::Watch if !outage_in_round => {
                    let named: Vec<usize> = run.round.iter().filter_map(|(b, _)| b.machine()).collect();
                    watch_checks(t, |i| named.contains(&i))?;
                }
                _ => {}
            }
        }
        let (Some(last), Some(reply)) = (&run.last, &run.reply) else { return Ok(()) };
        match last {
            Act::Watch if !before.outage => watch_checks(t, |_| false)?,
            Act::Drop { m } => {
                let m = machine(m);
                let (now, kept) = (state(after, &m.sandbox), after.rows.contains(&m.sandbox));
                if reply.ok && (kept || now != "gone") {
                    return fail("drop-forgets", format!("{}: drop answered ok, still {now}, row kept: {kept}", m.sandbox));
                }
                if !reply.ok && now != "gone" && !kept {
                    return fail("drop-keeps-row-on-failure", format!("{}: drop failed ({:?}) and forgot the row of a sandbox still {now}", m.sandbox, reply.err));
                }
            }
            Act::Wake { m } => {
                let m = machine(m);
                let (was, now) = (state(before, &m.sandbox), state(after, &m.sandbox));
                if reply.ok && now != "running" {
                    return fail("wake-runs", format!("{}: woke ok, now {now}", m.sandbox));
                }
                if !reply.ok && !before.outage && matches!(was, "running" | "stopped") {
                    return fail("wake-when-reachable", format!("{}: was {was}, provider up, wake failed: {:?}", m.sandbox, reply.err));
                }
            }
            Act::Delete { m } => {
                let m = machine(m);
                if !before.outage && !reply.ok {
                    return fail("delete-idempotent", format!("{}: delete failed with the provider up: {:?}", m.sandbox, reply.err));
                }
                if reply.ok && state(after, &m.sandbox) != "gone" {
                    return fail("delete-deletes", format!("{}: delete ok, still {}", m.sandbox, state(after, &m.sandbox)));
                }
            }
            Act::WakeMidWatch { m } if !before.outage => {
                let m = machine(m);
                let now = state(after, &m.sandbox);
                if reply.hung || (reply.ok && now == "stopped") {
                    return fail(
                        "wake-survives-watch",
                        format!("{}: woken while a watch pass ran, now {now}; the wake {}", m.sandbox, if reply.hung { "was still waiting 5s later" } else { "answered ok" }),
                    );
                }
            }
            Act::Stopped { m } => {
                let m = machine(m);
                let now = state(after, &m.sandbox);
                match reply.stopped {
                    Some(Some(said)) if said != (now == "stopped") => {
                        return fail("stopped-agrees", format!("{}: said stopped={said}, provider has it {now}", m.sandbox));
                    }
                    Some(None) if !before.outage && now != "gone" => {
                        return fail("stopped-answers", format!("{}: provider up and has it {now}, but no answer", m.sandbox));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
}
