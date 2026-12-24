//! A sandbox machine started for a task the reader is still writing, so the send
//! finds it up and cloned with an agent waiting on it. One at a time: the
//! composer starts it on a keystroke or dictation, the send takes it, and
//! anything else drops it.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures::FutureExt;
use serde::Serialize;
use serde_json::json;

use dray_core::events::ApprovalPolicy;
use dray_core::harness::Harness;
use dray_core::models::Effort;

use crate::{Cloud, OnStep, PlaceIo, PlaceStep, Placed, Placement, place_task, since};

/// Which machine: what `boat_start_machine` would be asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoatTarget {
    /// The project here, and its remote the machine clones.
    pub cwd: String,
    pub remote: String,
    pub size: Option<String>,
    /// The server holding the key, which makes the machine.
    pub key: String,
    /// The sandbox account the machine is on.
    pub provider: String,
}

/// What the agent on it starts on, as `prewarm_session` takes it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WarmAgent {
    pub harness: Harness,
    pub model: String,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
    pub fast: bool,
}

/// How often the agent on a held machine is asked for again. Its server drops a
/// spare 90s unasked, and a machine is held up to two minutes past the last
/// keystroke.
const AGENT_REFRESH: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct Warm {
    held: Option<Held>,
    /// Placement's calls, where a test swapped them in; else the target's own.
    #[cfg(test)]
    pub(crate) io: Option<Arc<dyn PlaceIo>>,
}

/// One machine, held or taken. The placement under way shares it.
#[derive(Clone)]
struct Held {
    target: BoatTarget,
    placed: Placement,
    now: Arc<Mutex<Now>>,
}

struct Now {
    done: Option<Placed>,
    step: PlaceStep,
    on_step: OnStep,
    dropped: bool,
    agent: WarmAgent,
    asked: Option<WarmAgent>,
}

fn lock(now: &Mutex<Now>) -> MutexGuard<'_, Now> {
    now.lock().unwrap_or_else(|e| e.into_inner())
}

impl Cloud {
    fn io_for(&self, target: &BoatTarget) -> Arc<dyn PlaceIo> {
        #[cfg(test)]
        if let Some(io) = self.state().warm.io.clone() {
            return io;
        }
        self.sandbox_io(&target.provider)
    }

    fn is_held(&self, now: &Arc<Mutex<Now>>) -> bool {
        let state = self.state();
        state.warm.held.as_ref().is_some_and(|h| Arc::ptr_eq(&h.now, now))
    }

    /// Asks the machine for a warm agent on the reader's picks. Not a server
    /// from before in-place spares, which would park one no task there can take.
    fn ask_agent(&self, now: &Mutex<Now>, force: bool) {
        let (placed, agent) = {
            let mut now = lock(now);
            let Some(placed) = now.done.clone().filter(|_| !now.dropped) else {
                return;
            };
            if self.server_older_than(&placed.server, since::BOAT_WARM) {
                return;
            }
            if !force && now.asked.as_ref() == Some(&now.agent) {
                return;
            }
            now.asked = Some(now.agent.clone());
            (placed, now.agent.clone())
        };
        let mut args = json!(agent);
        args["cwd"] = placed.path.into();
        args["worktree"] = true.into();
        self.tell(&placed.server, "prewarm_session", args);
    }

    /// Has a machine for `target` started, or kept, with `agent` warm on it once
    /// it is up. A machine for another target is dropped first.
    pub fn warm_boat(&self, target: BoatTarget, agent: WarmAgent) {
        let held = self.state().warm.held.clone();
        if let Some(held) = held.filter(|h| h.target == target) {
            lock(&held.now).agent = agent;
            return self.ask_agent(&held.now, false);
        }
        self.drop_boat_warm();
        let now = Arc::new(Mutex::new(Now {
            done: None,
            step: PlaceStep::Starting,
            on_step: Arc::new(|_| {}),
            dropped: false,
            agent,
            asked: None,
        }));
        let placed = self.clone().place_warm(target.clone(), now.clone()).boxed().shared();
        self.state().warm.held = Some(Held {
            target,
            placed: placed.clone(),
            now,
        });
        self.run(placed.map(drop));
    }

    async fn place_warm(self, target: BoatTarget, now: Arc<Mutex<Now>>) -> Result<Placed, crate::Error> {
        let io = self.io_for(&target);
        let noun = format!("{} machine", self.sandbox_label(&target.provider));
        let heard = now.clone();
        let on_step: OnStep = Arc::new(move |step| {
            let on_step = {
                let mut now = lock(&heard);
                now.step = step;
                now.on_step.clone()
            };
            on_step(step);
        });
        let placed = place_task(Some(&target.remote), &*io, on_step, &noun, None).await;
        match &placed {
            Ok(placed) => {
                let dropped = {
                    let mut now = lock(&now);
                    now.done = Some(placed.clone());
                    now.dropped
                };
                if dropped {
                    io.drop_machine(&placed.server);
                } else if self.is_held(&now) {
                    self.ask_agent(&now, true);
                    self.run(self.clone().keep_warm(now, placed.server.clone()));
                }
            }
            Err(_) => {
                let held = &mut self.state().warm.held;
                held.take_if(|h| Arc::ptr_eq(&h.now, &now));
            }
        }
        placed
    }

    /// Runs until the send takes the machine or something drops it.
    async fn keep_warm(self, now: Arc<Mutex<Now>>, server: String) {
        loop {
            self.sleep(AGENT_REFRESH).await;
            if !self.is_held(&now) {
                return;
            }
            self.ask_agent(&now, true);
            // One with no task yet is deleted once it reads ten minutes idle.
            self.tell(&server, "note_woken", json!({ "brief": false }));
        }
    }

    /// Deletes the held machine, or the one still starting once it is up.
    pub fn drop_boat_warm(&self) {
        let Some(held) = self.state().warm.held.take() else {
            return;
        };
        let up = {
            let mut now = lock(&held.now);
            now.dropped = true;
            now.done.clone()
        };
        if let Some(placed) = up {
            self.io_for(&held.target).drop_machine(&placed.server);
        }
    }

    /// The held machine's placement for a send to `target`, its steps from here
    /// reported to `on_step`, or `None` where none is held for it. Nothing drops
    /// it from now on.
    pub fn take_boat_warm(&self, target: &BoatTarget, on_step: OnStep) -> Option<Placement> {
        let held = self.state().warm.held.take_if(|h| h.target == *target)?;
        let at = {
            let mut now = lock(&held.now);
            now.on_step = on_step.clone();
            now.done.is_none().then_some(now.step)
        };
        if let Some(step) = at {
            on_step(step);
        }
        Some(held.placed)
    }

    /// What the held machine is for, where one is held.
    pub fn boat_warm_held(&self) -> Option<BoatTarget> {
        self.state().warm.held.as_ref().map(|h| h.target.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, Machines, server, settle};

    fn target() -> BoatTarget {
        BoatTarget {
            cwd: "/p".into(),
            remote: "github.com/o/app".into(),
            size: Some("large".into()),
            key: "local".into(),
            provider: "boat".into(),
        }
    }

    fn agent() -> WarmAgent {
        WarmAgent {
            harness: Harness::ClaudeCode,
            model: "haiku".into(),
            effort: Some(Effort::Low),
            permission_mode: ApprovalPolicy::Auto,
            fast: false,
        }
    }

    fn quiet() -> OnStep {
        Arc::new(|_| {})
    }

    /// A machine that waits to be released before it is up.
    fn machines() -> (Fake, Cloud, Arc<Machines>) {
        let fake = Fake::new();
        let cloud = fake.cloud();
        let io = Arc::new(Machines::new("github.com/o/app"));
        io.hold();
        cloud.state().warm.io = Some(io.clone());
        (fake, cloud, io)
    }

    #[tokio::test]
    async fn one_machine_is_started_its_agent_warmed_and_handed_to_the_send() {
        let (fake, cloud, io) = machines();
        cloud.warm_boat(target(), agent());
        cloud.warm_boat(target(), agent());
        settle().await;
        io.release();
        settle().await;
        assert_eq!(io.did().started, 1);
        let warm = json!({
            "harness": "claude_code", "model": "haiku", "effort": "low", "permissionMode": "auto",
            "fast": false, "cwd": "dray://m1/root/dray/app", "worktree": true,
        });
        assert_eq!(fake.calls("prewarm_session"), [("m1".into(), warm)]);
        let placed = cloud.take_boat_warm(&target(), quiet()).unwrap();
        assert_eq!(placed.await.unwrap().server, "m1");
        assert_eq!(cloud.boat_warm_held(), None);
        assert!(io.did().dropped.is_empty());
    }

    #[tokio::test]
    async fn a_send_hears_the_step_it_takes_it_at() {
        let (_, cloud, io) = machines();
        cloud.warm_boat(target(), agent());
        settle().await;
        let steps = Arc::new(Mutex::new(Vec::new()));
        let heard = steps.clone();
        let placed = cloud.take_boat_warm(&target(), Arc::new(move |s| heard.lock().unwrap().push(s)));
        io.release();
        placed.unwrap().await.unwrap();
        assert_eq!(*steps.lock().unwrap(), [PlaceStep::Starting, PlaceStep::Cloning]);
    }

    #[tokio::test]
    async fn a_send_for_another_size_or_provider_is_handed_nothing() {
        let (_, cloud, _io) = machines();
        cloud.warm_boat(target(), agent());
        let larger = BoatTarget {
            size: Some("xlarge".into()),
            ..target()
        };
        let elsewhere = BoatTarget {
            provider: "instabox".into(),
            ..target()
        };
        assert!(cloud.take_boat_warm(&larger, quiet()).is_none());
        assert!(cloud.take_boat_warm(&elsewhere, quiet()).is_none());
        assert_eq!(cloud.boat_warm_held(), Some(target()));
    }

    #[tokio::test]
    async fn a_machine_dropped_while_it_starts_is_deleted_once_it_is_up() {
        let (fake, cloud, io) = machines();
        cloud.warm_boat(target(), agent());
        settle().await;
        cloud.drop_boat_warm();
        assert!(io.did().dropped.is_empty());
        io.release();
        settle().await;
        assert_eq!(io.did().dropped, ["m1"]);
        assert!(fake.calls("prewarm_session").is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_machine_is_kept_from_reading_idle_and_a_taken_one_no_longer() {
        let (fake, cloud, io) = machines();
        cloud.warm_boat(target(), agent());
        settle().await;
        io.release();
        tokio::time::sleep(Duration::from_millis(60_500)).await;
        let woken = ("m1".to_string(), json!({ "brief": false }));
        assert_eq!(fake.calls("note_woken"), [woken.clone(), woken]);
        assert!(cloud.take_boat_warm(&target(), quiet()).is_some());
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert_eq!(fake.calls("note_woken").len(), 2);
    }

    #[tokio::test]
    async fn a_machine_for_another_target_is_dropped_before_the_next_starts() {
        let (_, cloud, io) = machines();
        cloud.warm_boat(target(), agent());
        settle().await;
        io.release();
        settle().await;
        let larger = BoatTarget {
            size: Some("xlarge".into()),
            ..target()
        };
        cloud.warm_boat(larger.clone(), agent());
        assert_eq!(io.did().dropped, ["m1"]);
        assert_eq!(cloud.boat_warm_held(), Some(larger));
    }

    #[tokio::test]
    async fn a_machine_that_would_not_start_is_held_no_more_and_an_old_one_gets_no_agent() {
        let (fake, cloud, io) = machines();
        io.release();
        io.fail_start("over your limit");
        cloud.warm_boat(target(), agent());
        settle().await;
        assert_eq!(cloud.boat_warm_held(), None);

        let (old, cloud, io) = machines();
        cloud.set_servers(vec![server("m1", json!({ "release": "0.27.0" }))]);
        cloud.warm_boat(target(), agent());
        settle().await;
        io.release();
        settle().await;
        assert!(cloud.boat_warm_held().is_some());
        assert!(fake.calls("prewarm_session").is_empty() && old.calls("prewarm_session").is_empty());
    }

    #[tokio::test]
    async fn new_picks_move_the_warm_agent_and_the_same_ones_do_not() {
        let (fake, cloud, io) = machines();
        cloud.warm_boat(target(), agent());
        settle().await;
        io.release();
        settle().await;
        cloud.warm_boat(target(), agent());
        assert_eq!(fake.calls("prewarm_session").len(), 1);
        let faster = WarmAgent { fast: true, ..agent() };
        cloud.warm_boat(target(), faster);
        assert_eq!(fake.calls("prewarm_session").len(), 2);
    }
}
