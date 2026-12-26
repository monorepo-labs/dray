//! A server keeping its own agent CLIs current (#2378): every six hours on a
//! `dray-serve`, app open or not, and now, from its row's Update agents.
//!
//! **This Mac is the app's** (`useAutoUpdateAgents`), so `dray --serve` never
//! runs [`run`]: two checks would race each other to one updater. The rules
//! are the app's too: one at a time, a failed version left until a newer one
//! is out or the server restarts, and an agent that overwrites its files in
//! place waited on until no turn runs on it.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde::Serialize;
use ts_rs::TS;

use crate::agent_updates::{check_agent_updates, run_update, AgentUpdate};
use crate::harness::Harness;

/// Late enough that a server just installed has heard the app's switch, which
/// is sent on connect.
const FIRST_CHECK: Duration = Duration::from_secs(5 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const IDLE_POLL: Duration = Duration::from_secs(5);

/// What an update asked for by hand did to one agent.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AgentRun {
    pub label: String,
    pub latest: String,
    pub outcome: AgentOutcome,
    /// Why it failed.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum AgentOutcome {
    Updated,
    /// Runs on its own once the agent's turn ends.
    Waiting,
    Failed,
}

/// Settings' Update agents automatically switch, as this server holds it.
/// Off stops what runs by itself, here and on the bases this server owns.
pub async fn auto_on() -> bool {
    crate::settings::read().await.auto_update_agents
}

pub async fn set_auto_update_agents(on: bool) -> Result<bool, String> {
    crate::settings::update(|s| s.auto_update_agents = on).await.map_err(|e| format!("{e:#}"))?;
    Ok(on)
}

/// Notes whether the app takes beta releases, which this server's sandbox
/// bases then take too.
pub async fn set_dray_beta(on: bool) -> Result<bool, String> {
    crate::settings::update(|s| s.dray_beta = on).await.map_err(|e| format!("{e:#}"))?;
    Ok(on)
}

/// Whether this agent's updater overwrites files a live child reads:
/// `overwritesInPlace` in agentUpdates.ts, for a server with no app.
fn overwrites_in_place(harness: Harness) -> bool {
    matches!(harness, Harness::Pi | Harness::Omp | Harness::Fx | Harness::OpenCode)
}

/// Each agent's last attempted version, which a failure leaves standing.
static TRIED: LazyLock<Mutex<HashMap<Harness, String>>> = LazyLock::new(Default::default);
/// Agents being overwritten in place, whose sends wait.
static HELD: LazyLock<Mutex<HashSet<Harness>>> = LazyLock::new(Default::default);
/// Agents whose update waits on a turn, so two rounds never both wait.
static WAITING: LazyLock<Mutex<HashSet<Harness>>> = LazyLock::new(Default::default);

fn lock<T>(held: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    held.lock().unwrap_or_else(|e| e.into_inner())
}

/// `harness` kept from starting a turn while its files are overwritten.
pub(crate) struct Hold(Harness);

impl Hold {
    /// `None` while a turn runs. Held before the look, so a send landing in
    /// between either counts as a turn here or waits in [`wait_out_update`].
    async fn take(harness: Harness) -> Option<Hold> {
        if !lock(&HELD).insert(harness) {
            return None;
        }
        let hold = Hold(harness);
        (!crate::session::manager().harness_busy(harness).await).then_some(hold)
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        lock(&HELD).remove(&self.0);
    }
}

/// One agent at a time, taken before its [`Hold`]: held while queued behind
/// another's updater, its sends would wait on that one too.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Holds a send until its agent's files are whole again.
pub async fn wait_out_update(harness: Harness) {
    while lock(&HELD).contains(&harness) {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// Holds sends to `harness` for an update asked for outside a round,
/// once no turn runs on it. The app holds its own Send meanwhile, but a phone,
/// a bot or a routine sends too. Nothing for one that installs beside.
pub(crate) async fn hold_sends(harness: Harness) -> Option<(tokio::sync::MutexGuard<'static, ()>, Hold)> {
    while overwrites_in_place(harness) {
        let turn = TURN.lock().await;
        if let Some(hold) = Hold::take(harness).await {
            return Some((turn, hold));
        }
        drop(turn);
        tokio::time::sleep(IDLE_POLL).await;
    }
    None
}

/// Checks and updates this server's agents every six hours, for its life.
/// A sandbox Dray made for one task or for a base is left alone: its agents
/// are its base's, which the server owning that base updates, and a second
/// updater there would race that one's.
pub async fn run(sink: crate::sink::Sink) {
    tokio::time::sleep(FIRST_CHECK).await;
    loop {
        if auto_on().await && !crate::cloud_machine::is_throwaway().await {
            for run in round(&sink, false).await {
                eprintln!("[agents] {} {}: {:?} {}", run.label, run.latest, run.outcome, run.error.unwrap_or_default());
            }
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

/// Asks every vendor now and updates each agent behind, whatever failed
/// before. Answers once all but the ones waiting on a turn have run.
pub async fn update_agents(sink: crate::sink::Sink) -> Vec<AgentRun> {
    round(&sink, true).await
}

async fn round(sink: &crate::sink::Sink, asked: bool) -> Vec<AgentRun> {
    let behind = due(check_agent_updates().await.into_iter().filter_map(|c| c.update).collect(), asked, &lock(&TRIED));
    let mut runs = Vec::new();
    for update in behind {
        let _turn = TURN.lock().await;
        let hold = match overwrites_in_place(update.harness) {
            true => match Hold::take(update.harness).await {
                Some(hold) => Some(hold),
                None => {
                    runs.push(answer(&update, AgentOutcome::Waiting, None));
                    wait_for_turn(sink.clone(), update, asked);
                    continue;
                }
            },
            false => None,
        };
        runs.push(attempt(&update).await);
        drop(hold);
    }
    if runs.iter().any(|r| r.outcome == AgentOutcome::Updated) {
        reread_models(sink).await;
    }
    runs
}

/// What a round takes: everything behind when asked, else what has not been
/// tried at that version.
fn due(behind: Vec<AgentUpdate>, asked: bool, tried: &HashMap<Harness, String>) -> Vec<AgentUpdate> {
    behind.into_iter().filter(|u| asked || tried.get(&u.harness) != Some(&u.latest)).collect()
}

fn answer(update: &AgentUpdate, outcome: AgentOutcome, error: Option<String>) -> AgentRun {
    AgentRun { label: update.label.clone(), latest: update.latest.clone(), outcome, error }
}

async fn attempt(update: &AgentUpdate) -> AgentRun {
    lock(&TRIED).insert(update.harness, update.latest.clone());
    match run_update(update.harness).await {
        Ok(None) => answer(update, AgentOutcome::Updated, None),
        Ok(Some(_)) => answer(update, AgentOutcome::Failed, Some("the version did not change".into())),
        Err(e) => answer(update, AgentOutcome::Failed, Some(e)),
    }
}

/// Updates an agent once no turn runs on it. One waiting by itself gives up
/// if the switch goes off.
fn wait_for_turn(sink: crate::sink::Sink, update: AgentUpdate, asked: bool) {
    if !lock(&WAITING).insert(update.harness) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(IDLE_POLL).await;
            if !asked && !auto_on().await {
                break;
            }
            let _turn = TURN.lock().await;
            if let Some(hold) = Hold::take(update.harness).await {
                let run = attempt(&update).await;
                drop(hold);
                eprintln!("[agents] {} {}: {:?} {}", run.label, run.latest, run.outcome, run.error.unwrap_or_default());
                reread_models(&sink).await;
                break;
            }
        }
        lock(&WAITING).remove(&update.harness);
    });
}

/// A new CLI can ship new models, and every list is kept for the server's
/// life, so the pickers are told to ask again.
async fn reread_models(sink: &crate::sink::Sink) {
    crate::refresh_models().await;
    let _ = sink.emit("models_changed", ());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(harness: Harness, latest: &str) -> AgentUpdate {
        AgentUpdate { harness, label: harness.label().into(), current: "1.0.0".into(), latest: latest.into() }
    }

    #[test]
    fn a_failed_version_waits_for_a_newer_one_unless_asked() {
        let tried = HashMap::from([(Harness::Codex, "2.0.0".to_string())]);
        let names = |asked, latest| {
            due(vec![update(Harness::Codex, latest), update(Harness::Grok, "3.0.0")], asked, &tried)
                .into_iter()
                .map(|u| u.harness)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(false, "2.0.0"), [Harness::Grok]);
        assert_eq!(names(false, "2.0.1"), [Harness::Codex, Harness::Grok]);
        assert_eq!(names(true, "2.0.0"), [Harness::Codex, Harness::Grok]);
    }

    #[tokio::test]
    async fn a_send_waits_out_an_in_place_update() {
        let hold = Hold::take(Harness::Fx).await.expect("nothing runs here");
        assert!(Hold::take(Harness::Fx).await.is_none(), "one updater at a time");
        let sent = tokio::spawn(wait_out_update(Harness::Fx));
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!sent.is_finished(), "the send went out mid-update");
        wait_out_update(Harness::Codex).await;
        drop(hold);
        tokio::time::timeout(Duration::from_secs(2), sent).await.expect("released").unwrap();
    }
}
