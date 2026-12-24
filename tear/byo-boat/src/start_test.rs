//! Starting a task machine, the app's own `boat_start_machine`, cut off
//! partway: the provider going away mid-start, or this server stopping
//! mid-start (an update's restart, a quit, a crash). Whatever happens, every
//! sandbox on the reader's account must be one this server can still find —
//! a row in its machine list — or `watch` never stops or deletes it and it
//! bills the reader until they find it by hand.
//!
//! The start can't succeed against the fake: once the sandbox runs it waits
//! up to six minutes for dray-serve at the provider's public TLS address,
//! which nothing here can answer. So every start here ends in a failure, a
//! cut, or a cut during that wait.

use crate::world::{block_on, env, Snap, Trial};
use dray_core::byo_boat::{self, sandbox::Provider};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tear_host::{Choice, Failure, Host, HostCtx, Hosts, Test, TestInfo, World};

/// The bug `--plant-bug` turns on: a failed start's sandbox is never deleted.
pub const BUG: &str = "start-forgets-cleanup";

/// How long a start runs before the server is cut off during the wait for
/// its machine's server, which against the fake never ends. Under tear's
/// ten seconds for one act.
const WAIT_CUT: Duration = Duration::from_secs(7);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum Act {
    /// A start, and this server stops once `calls` provider calls have
    /// answered: the next one never returns.
    StartCut { calls: u8 },
    /// A start, and the provider becomes unreachable once `calls` have answered.
    StartOutage { calls: u8 },
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Reply {
    /// "ok", "err", "cut-call" (cut while a provider call was out) or
    /// "cut-wait" (cut while waiting for the machine's server).
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub err: Option<String>,
}

pub struct Run {
    pub t: Trial,
    pub bug: bool,
    pub last: Option<(Act, Reply)>,
}

pub struct StartHost {
    pub p: Provider,
}

/// Runs a start until it ends, a call is held (`cut`) or the wait cut.
async fn start(p: Provider, cut: bool) -> Reply {
    let e = env();
    let held = e.proxy.held();
    tokio::pin!(held);
    held.as_mut().enable();
    let mut task = tokio::spawn(byo_boat::boat_start_machine("o/r".into(), None, Some(p.id().into())));
    let ended = tokio::select! {
        r = &mut task => Ok(r),
        _ = &mut held, if cut => Err("cut-call"),
        _ = tokio::time::sleep(WAIT_CUT) => Err("cut-wait"),
    };
    match ended {
        Ok(Ok(Ok(_))) => Reply { outcome: "ok".into(), err: None },
        Ok(Ok(Err(err))) => Reply { outcome: "err".into(), err: Some(err) },
        Ok(Err(join)) => Reply { outcome: "err".into(), err: Some(join.to_string()) },
        Err(at) => {
            // The server is gone: nothing after this point of the start runs.
            task.abort();
            let _ = task.await;
            e.proxy.release();
            Reply { outcome: at.into(), err: None }
        }
    }
}

impl Host for StartHost {
    type App = Run;
    type Action = Act;
    type Reply = Reply;
    type Snap = Value;

    fn open(&self, ctx: &HostCtx) -> Result<Run, Failure> {
        let t = block_on(Trial::open(self.p, false)).map_err(|e| Failure::assert("open", e))?;
        Ok(Run { t, bug: ctx.bug.as_deref() == Some(BUG), last: None })
    }

    fn act(&self, run: &mut Run, a: Act, _ctx: &HostCtx) -> Result<Reply, Failure> {
        let e = env();
        let began = std::time::Instant::now();
        let t = &mut run.t;
        t.before = t.snap.clone();
        let reply = block_on(async {
            match a {
                Act::StartCut { calls } => {
                    e.proxy.hold_after(calls as usize);
                    start(t.p, true).await
                }
                Act::StartOutage { calls } => {
                    e.proxy.outage(calls as usize);
                    let r = start(t.p, false).await;
                    e.proxy.restore();
                    r
                }
            }
        });
        if run.bug {
            // A start that keeps no row for what it made and deletes nothing.
            block_on(async {
                for saved in dray_core::machines::load().await {
                    if saved.byo.is_some() {
                        let _ = dray_core::machines::remove(&saved.id).await;
                    }
                }
            });
        }
        t.snap = block_on(async {
            // A create cut off is asked for again and taken back by a task of
            // its own, which outlives the cut here: a box it is deleting is no
            // orphan, nor is its retry the next act's.
            while !run.bug && byo_boat::busy() && began.elapsed() < Duration::from_secs(9) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            t.observe().await
        });
        run.last = Some((a, reply.clone()));
        Ok(reply)
    }

    fn observe(&self, run: &Run, _ctx: &HostCtx) -> Option<Value> {
        Some(json!({ "snap": run.t.snap }))
    }

    fn close(&self, run: Run, _ctx: &HostCtx) {
        run.t.close();
    }
}

pub struct StartTest {
    pub p: Provider,
    /// `start-cut-*` cuts the server off; `start-outage-*` takes the provider away.
    pub cut: bool,
}

fn orphans(snap: &Snap) -> Vec<String> {
    snap.boxes.iter().filter(|(id, st)| *st != "gone" && !snap.rows.contains(id)).map(|(id, st)| format!("{id} ({st})")).collect()
}

impl Test for StartTest {
    type State = ();
    type Action = Act;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: format!("start-{}-{}", if self.cut { "cut" } else { "outage" }, self.p.id()),
            description: Some(format!("{} task machine starts cut off by an outage or a restart", self.p.label())),
            max_steps: Some(2),
            bug: Some(BUG.into()),
            services: None,
            hosts: vec!["byo".into()],
            concurrency: None,
            allow_pending: None,
            processes: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("byo", StartHost { p: self.p })
    }

    fn state(&self) {}

    fn choices(&self, _w: &World<'_, ()>) -> Vec<Choice<Act>> {
        let mut out = Vec::new();
        for calls in 0..=8u8 {
            out.push(Choice::exact(if self.cut { Act::StartCut { calls } } else { Act::StartOutage { calls } }));
        }
        out
    }

    fn act(&self, w: &mut World<'_, ()>, action: Act) -> Result<(), Failure> {
        w.send("byo", action);
        Ok(())
    }

    fn check(&self, w: &World<'_, ()>) -> Result<(), Failure> {
        let run = w.app::<Run>("byo");
        let left = orphans(&run.t.snap);
        if !left.is_empty() {
            let (how, outcome) = run
                .last
                .as_ref()
                .map(|(a, r)| (format!(" after {a:?} ended {} {:?}", r.outcome, r.err), r.outcome.as_str()))
                .unwrap_or_default();
            // One name per way in, so each is its own failure.
            let name = match outcome {
                "err" => "failed-start-deletes-its-sandbox",
                "cut-call" => "cut-start-leaves-no-orphan",
                _ => "no-orphan-sandbox",
            };
            return Err(Failure::assert(
                name,
                format!("{} on the provider with no machine row here{how}: nothing will ever stop or delete it", left.join(", ")),
            ));
        }
        Ok(())
    }
}
