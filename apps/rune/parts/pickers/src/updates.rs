//! The agents' own updates (`useAgentUpdates.ts`, `agentUpdates.ts`), and the
//! line under the new task's box that says how the picked one's goes
//! (`AgentUpdateLine.tsx`).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::{El, Side, TextStyle, Tx, icon, row, text};
use serde::Deserialize;
use ui_base::agents::{auto_update_agents, enabled_agents, tell_server};
use ui_base::cloud::ServerStatus;
use ui_base::dray_core::harness::Harness;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Tip, Variant, spinner};
use ui_base::store::LOCAL;
use ui_base::{App, Page, Reply, Shortcut, Value, error_text, fade, json, keycaps, radius, type_};

use crate::State;

/// Not at launch itself: every agent's `--version` and a fetch each would
/// compete with the reads the first screen waits on.
const FIRST_CHECK: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const DONE: Duration = Duration::from_secs(4);

/// A newer version of an agent's CLI (the core keeps its own fields private).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AgentUpdate {
    pub harness: Harness,
    pub label: String,
    pub latest: String,
}

#[derive(Deserialize)]
struct AgentCheck {
    harness: Harness,
    update: Option<AgentUpdate>,
}

#[derive(Default)]
pub struct Updates {
    pub known: Vec<AgentUpdate>,
    pub running: Option<Harness>,
    pub done: Option<Harness>,
    /// Per agent, since a second one's update must not wipe the first's failure.
    pub failed: HashMap<Harness, String>,
    /// Moves as an update starts and as it ends. A check spanning either read a
    /// binary being replaced, and would bring back what was just installed.
    generation: u64,
    /// Each agent's last version tried. A failure stays on the list, so without
    /// this a failing updater would run again the moment it finished.
    tried: HashMap<Harness, String>,
    started: bool,
    /// The servers last seen connected.
    told: HashSet<String>,
}

fn updates(app: &mut App) -> &mut Updates {
    &mut app.part_mut::<State>().updates
}

/// Whether this agent's updater writes over files a running one reads. The
/// others install beside it, so only these wait on a turn and hold Send.
fn overwrites_in_place(harness: Harness) -> bool {
    matches!(harness, Harness::Pi | Harness::Omp | Harness::Fx | Harness::OpenCode)
}

/// The link is up: This Mac hears the switch and the channel, and the first
/// time the checks begin.
pub fn connected(app: &mut App) {
    tell_server(app, LOCAL);
    if !std::mem::replace(&mut updates(app).started, true) {
        app.after(FIRST_CHECK, |app, _| check(app));
        again(app);
    }
}

fn again(app: &App) {
    app.after(CHECK_EVERY, |app, _| {
        check(app);
        again(app);
    });
}

/// A server that just came up hears them too.
pub fn servers_moved(app: &mut App) {
    let servers = app.cloud.servers().into_iter();
    let up = servers.filter(|s| s.status == ServerStatus::Connected);
    let up: HashSet<_> = up.map(|s| s.id).collect();
    let was = std::mem::replace(&mut updates(app).told, up.clone());
    up.difference(&was).for_each(|s| tell_server(app, s));
}

pub fn check(app: &mut App) {
    let asked = updates(app).generation;
    app.call("check_agent_updates", json!({}), move |app, reply, _| {
        let held = updates(app);
        // Mid-update, any answer about that binary is about to be wrong.
        if asked != held.generation || held.running.is_some() {
            return;
        }
        // A failed check keeps the last answer rather than drawing one.
        let checks: Option<Vec<AgentCheck>> = reply.ok().and_then(|v| serde_json::from_value(v).ok());
        for check in checks.unwrap_or_default() {
            held.known.retain(|u| u.harness != check.harness);
            held.known.extend(check.update);
        }
    });
}

pub fn update(app: &mut App, harness: Harness) {
    let held = updates(app);
    held.generation += 1;
    held.running = Some(harness);
    held.failed.remove(&harness);
    app.call("update_agent", json!({ "harness": harness }), move |app, reply, _| {
        landed(app, harness, reply);
        // A check that landed meanwhile was dropped, and owes every other agent
        // its answer.
        check(app);
    });
}

fn landed(app: &mut App, harness: Harness, reply: Reply) {
    let held = updates(app);
    held.generation += 1;
    held.running = None;
    let still = match reply {
        Ok(still) => serde_json::from_value::<Option<AgentUpdate>>(still).unwrap_or(None),
        Err(e) => return drop(held.failed.insert(harness, error_text(&e))),
    };
    held.known.retain(|u| u.harness != harness);
    if let Some(still) = still {
        // The updater ended well and nothing moved. A terminal is where the
        // reader can see why, so it is drawn as a failure.
        held.known.push(still);
        held.failed.insert(harness, "the version did not change".into());
        return;
    }
    held.done = Some(harness);
    // A new version can bring new models, and most lists are kept for good.
    app.chats(|store| store.refresh_models());
    app.after(DONE, move |app, _| {
        let held = updates(app);
        if held.done == Some(harness) {
            held.done = None;
        }
    });
}

/// The update to run by itself now.
fn next_auto<'a>(
    known: &'a [AgentUpdate],
    enabled: &[Harness],
    turn_running: impl Fn(Harness) -> bool,
    tried: &HashMap<Harness, String>,
) -> Option<&'a AgentUpdate> {
    known.iter().find(|u| {
        enabled.contains(&u.harness)
            && tried.get(&u.harness) != Some(&u.latest)
            && !(overwrites_in_place(u.harness) && turn_running(u.harness))
    })
}

/// Runs updates as checks find them, one at a time.
pub fn run_next(app: &mut App) {
    let Some(held) = app.part::<State>().map(|s| &s.updates) else {
        return;
    };
    if held.known.is_empty() || held.running.is_some() || !auto_update_agents(app) {
        return;
    }
    let running = |harness| app.store.turn_running_on(harness);
    let next = next_auto(&held.known, &enabled_agents(app), running, &held.tried);
    let Some((harness, latest)) = next.map(|u| (u.harness, u.latest.clone())) else {
        return;
    };
    updates(app).tried.insert(harness, latest);
    update(app, harness);
}

/// Why a send waits: the agent's files are being written over.
pub fn holds_send(app: &App) -> Option<String> {
    let harness = app.store.controls.harness;
    let running = app.part::<State>()?.updates.running == Some(harness);
    if !running || !overwrites_in_place(harness) || app.store.active_server() != LOCAL {
        return None;
    }
    let agents = app.store.agents_on(LOCAL).unwrap_or_default();
    let label = agents.iter().find(|a| a.harness == harness).map(|a| a.label.clone());
    let label = label.unwrap_or_else(|| harness.wire_name());
    Some(format!("Updating {label}. Send once it finishes."))
}

/// The terminal is opened from this process: the server may be a background job
/// with no screen to open one on.
fn update_in_terminal(app: &mut App, harness: Harness) {
    let land = move |app: &mut App, reply: Reply, _: &mut Tx| {
        if let Err(e) = reply {
            updates(app).failed.insert(harness, error_text(&e));
        }
    };
    let Some(handle) = app.handle() else {
        return app.call("update_agent_in_terminal", json!({ "harness": harness }), land);
    };
    std::thread::spawn(move || {
        let opened = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| rt.block_on(ui_base::dray_core::agent_updates::update_agent_in_terminal(harness)));
        let reply = opened.map(|()| Value::Null).map_err(Value::from);
        handle.update(move |app, tx| land(app, reply, tx));
    });
}

/// What the line has to say, if anything.
struct Now<'a> {
    harness: Harness,
    held: &'a Updates,
    update: Option<&'a AgentUpdate>,
    failure: Option<&'a str>,
    auto: bool,
    /// A turn of this agent is running over files the update would write.
    waiting: bool,
}

impl<'a> Now<'a> {
    fn of(app: &'a App) -> Option<Now<'a>> {
        let held = &app.part::<State>()?.updates;
        let harness = app.store.controls.harness;
        Some(Now {
            harness,
            held,
            update: held.known.iter().find(|u| u.harness == harness),
            failure: held.failed.get(&harness).map(String::as_str),
            auto: auto_update_agents(app),
            waiting: overwrites_in_place(harness) && app.store.turn_running_on(harness),
        })
    }

    fn done(&self) -> bool {
        self.held.done == Some(self.harness)
    }

    fn blocked(&self) -> bool {
        self.waiting || self.held.running.is_some()
    }
}

/// The chord, which answers only while the Update button is up and can be pressed.
pub fn pressed(app: &mut App) -> bool {
    let up = app.nav.page.is_new() && app.nav.page != Page::Feed;
    let ready = Now::of(app).filter(|n| {
        let shown = !n.auto && !n.done() && n.update.is_some() && n.failure.is_none();
        up && shown && !n.blocked()
    });
    let Some(harness) = ready.map(|n| n.harness) else {
        return false;
    };
    update(app, harness);
    true
}

/// Draws it, while there is something to say.
pub fn line(app: &App) -> Option<El> {
    let now = Now::of(app)?;
    let (look, harness) = (app.look(), now.harness);
    let ink = fade(look.c.muted_foreground, 0.6);
    let said = |words: String| text(words).font(type_::UI).color(ink);
    let line = |all: Vec<El>| row().h(24.0).min_w(0.0).shrink().gap(4.0).items_center().children(all);
    if now.done() {
        let check = icon(&lucide::CHECK, 12.0).color(ink);
        return Some(line(vec![check, said("Updated".into())]));
    }
    let update = now.update?;
    let label = &update.label;
    let button = |words: &'static str| Button::new("agent-update").label(words).variant(Variant::Ghost);
    if let Some(why) = now.failure {
        let words = said(format!("{label} update failed: {why}"));
        let words = words.truncate().min_w(0.0).shrink().help(why);
        let run = button("Run in Terminal").size(Size::Xs).ink(ink).build(look);
        let run = run.on_press(move |app: &mut App, _: &mut Tx| update_in_terminal(app, harness));
        return Some(line(vec![words, run.shrink_by(0.0)]));
    }
    let busy = now.held.running == Some(harness);
    if now.auto {
        return busy.then(|| line(vec![spinner(12.0, ink), said(format!("Updating {label}…"))]));
    }

    let words = text(format!("{label} update available")).font(type_::UI);
    let words = words.color(look.c.accent_add).truncate().min_w(0.0).shrink();
    let held = now.blocked();
    let mut go = button(if busy { "Updating…" } else { "Update" })
        .size(Size::Xs)
        .ink(ink);
    if busy {
        go = go.leading(spinner(12.0, ink));
    }
    let mut go = go.build(look).shrink_by(0.0);
    // Held rather than disabled, which would hear no pointer and open no tooltip.
    go = match held {
        true => go.cursor(rune::Cursor::Default).opacity(0.5),
        false => go.on_press(move |app: &mut App, _: &mut Tx| self::update(app, harness)),
    };
    if now.waiting && !busy {
        let why = format!("Waiting for the running {label} turn to finish.");
        go = app.tip("agent-update", go, Tip::new(why).side(Side::Bottom));
    }
    let keys = (!busy).then(|| caps(app, held));
    Some(line(
        [Some(words), Some(go), keys.flatten()].into_iter().flatten().collect(),
    ))
}

/// Its chord in caps of 16, fainter while it answers nothing.
fn caps(app: &App, held: bool) -> Option<El> {
    let c = &app.look().c;
    let (fill, ink) = match held {
        true => (fade(c.muted, 0.4), fade(c.muted_foreground, 0.6)),
        false => (c.muted, c.muted_foreground),
    };
    let font = type_::medium(TextStyle {
        size: 10.0,
        ..type_::XS
    });
    let cap = |cap: String| {
        let words = text(cap).font(font).color(ink);
        let cap = row().h(16.0).min_w(16.0).px(4.0).center().radius(radius::SM);
        cap.fill(fill).child(words)
    };
    let caps = keycaps(app, Shortcut::AgentUpdate);
    (!caps.is_empty()).then(|| {
        row()
            .gap(4.0)
            .items_center()
            .shrink_by(0.0)
            .children(caps.into_iter().map(cap))
    })
}

/// `agentUpdates.test.ts`, bar `turnRunningOn`, which is the store's, and
/// `agentRunsSaid`, which `servers` has.
#[cfg(test)]
mod tests {
    use super::Harness::*;
    use super::*;

    const ALL: [Harness; 5] = [ClaudeCode, Codex, Pi, Fx, Grok];

    fn behind(of: &[(Harness, &str)]) -> Vec<AgentUpdate> {
        let update = |(harness, latest): &(Harness, &str)| AgentUpdate {
            harness: *harness,
            label: harness.label().into(),
            latest: latest.to_string(),
        };
        of.iter().map(update).collect()
    }

    fn next(of: &[Harness], enabled: &[Harness], running: &[Harness]) -> Option<Harness> {
        let of: Vec<_> = of.iter().map(|h| (*h, "2.0.0")).collect();
        let next = next_auto(&behind(&of), enabled, |h| running.contains(&h), &HashMap::new()).cloned();
        next.map(|u| u.harness)
    }

    #[test]
    fn takes_the_first_update_behind_of_an_agent_left_on() {
        assert_eq!(next(&[Codex, Grok], &ALL, &[]), Some(Codex));
        assert_eq!(next(&[], &ALL, &[]), None);
        assert_eq!(next(&[Codex], &[ClaudeCode], &[]), None);
    }

    #[test]
    fn tries_a_version_once_and_a_newer_one_again() {
        let tried = HashMap::from([(Codex, "2.0.0".to_string())]);
        let next = |latest| next_auto(&behind(&[(Codex, latest)]), &ALL, |_| false, &tried).cloned();
        assert!(next("2.0.0").is_none());
        assert_eq!(next("2.0.1").unwrap().latest, "2.0.1");
    }

    #[test]
    fn holds_pi_and_fx_while_their_turn_runs_and_moves_on() {
        assert_eq!(next(&[Pi, Fx], &ALL, &[Pi, Fx]), None);
        assert_eq!(next(&[Pi, Grok], &ALL, &[Pi, Fx]), Some(Grok));
        assert_eq!(
            next(&[ClaudeCode], &ALL, &ALL),
            Some(ClaudeCode),
            "it installs beside itself"
        );
    }
}
