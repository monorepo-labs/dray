//! Which agents the reader can pick, by what they left on in Settings and what
//! a server can run (`useEnabledAgents.ts`).

use dray_core::harness::Harness;
use dray_core::models::Effort;
use rune::El;
use serde_json::json;
use ui_icons::AgentIcon;
use ui_store::Agent;

use crate::App;

/// Holds the agents turned *off*, so one a later build adds starts on.
const OFF: &str = "ade.disabledAgents";
const AUTO_UPDATE: &str = "ade.autoUpdateAgents";

/// Dray's own agents, as every list of them is ordered.
pub const AGENTS: [Harness; 8] = [
    Harness::ClaudeCode,
    Harness::Codex,
    Harness::Pi,
    Harness::Omp,
    Harness::Fx,
    Harness::Grok,
    Harness::OpenCode,
    Harness::Antigravity,
];

fn is_added(agent: Harness) -> bool {
    matches!(agent, Harness::Acp(_))
}

fn off(app: &App) -> Vec<Harness> {
    let held = app.prefs.get(OFF).and_then(|v| v.as_array());
    let read = |v: &serde_json::Value| serde_json::from_value(v.clone()).ok();
    held.into_iter().flatten().filter_map(read).collect()
}

/// Whether the reader turned `agent` off.
pub fn agent_off(app: &App, agent: Harness) -> bool {
    off(app).contains(&agent)
}

/// Dray's own agents left on. All of them where a file says none, since a new
/// task needs somewhere to start.
pub fn enabled_agents(app: &App) -> Vec<Harness> {
    let off = off(app);
    let on: Vec<_> = AGENTS.into_iter().filter(|a| !off.contains(a)).collect();
    if on.is_empty() { AGENTS.to_vec() } else { on }
}

/// Turns one agent on or off. The last of Dray's own standing stays on: an added
/// one can go missing with its server.
pub fn set_agent_enabled(app: &mut App, agent: Harness, on: bool) {
    let mut next = off(app);
    next.retain(|a| *a != agent);
    if !on {
        next.push(agent);
    }
    if !is_added(agent) && AGENTS.iter().all(|a| next.contains(a)) {
        return;
    }
    app.prefs.set(OFF, json!(next));
}

/// Every agent a picker offers on `server`: Dray's own left on, then the ones
/// added there that can run.
pub fn picker_agents(app: &App, server: &str) -> Vec<Harness> {
    let mut agents = enabled_agents(app);
    let there = app.store.agents_on(server).unwrap_or_default().iter();
    let added = there.filter(|a| a.acp.is_some() && a.available && !agent_off(app, a.harness));
    agents.extend(added.map(|a| a.harness));
    agents
}

/// What `server` says of an agent added over ACP, else what any does: a machine
/// a task was just carried to has said nothing yet.
fn added_agent<'a>(app: &'a App, agent: Harness, server: &str) -> Option<&'a Agent> {
    let on = |server: &str| app.store.agents_on(server)?.iter().find(|a| a.harness == agent);
    on(server).or_else(|| app.store.agent_servers().find_map(on))
}

/// The name a reader knows an agent by.
pub fn agent_label<'a>(app: &'a App, agent: Harness, server: &str) -> &'a str {
    let own = agent.label();
    match is_added(agent) {
        true => added_agent(app, agent, server).map_or(own, |a| &a.label),
        false => own,
    }
}

/// An agent's mark in its own colours, for where the agent is the subject.
pub fn agent_mark(app: &App, agent: Harness, server: &str, size: f32, ink: rune::Color) -> El {
    let said = is_added(agent).then(|| added_agent(app, agent, server)).flatten();
    let label = said.map(|a| a.label.as_str());
    let icon = said.and_then(|a| a.acp.as_ref()?.icon.as_deref());
    AgentIcon::new(agent).brand().added(label, icon).el(size, ink)
}

/// How hard a model thinks, as every picker words it.
pub fn effort_label(effort: Effort) -> &'static str {
    match effort {
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
        Effort::Xhigh => "Extra High",
        Effort::Ultra => "Ultra",
        Effort::Max => "Max",
    }
}

/// Whether agents update themselves.
pub fn auto_update_agents(app: &App) -> bool {
    app.prefs.bool(AUTO_UPDATE).unwrap_or(true)
}

/// Turns that on or off, here and on every server.
pub fn set_auto_update_agents(app: &mut App, on: bool) {
    app.prefs.set(AUTO_UPDATE, on);
    tell_auto_update(app, ui_store::LOCAL);
    let servers = app.cloud.servers().into_iter();
    for server in servers.filter(|s| s.status == ui_cloud::ServerStatus::Connected) {
        tell_auto_update(app, &server.id);
    }
}

/// Each server updates its own agents with this app closed, so each keeps a copy
/// of the switch. Told as it moves, and again on every connect.
pub fn tell_auto_update(app: &mut App, server: &str) {
    let on = json!({ "on": auto_update_agents(app) });
    // An older server refuses it, and updates nothing by itself.
    app.call_to(Some(server), "set_auto_update_agents", on, |_, _, _| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_start_on_and_come_back_in_picker_order() {
        let mut app = App::bare();
        assert_eq!(enabled_agents(&app), AGENTS);
        set_agent_enabled(&mut app, Harness::Codex, false);
        set_agent_enabled(&mut app, Harness::ClaudeCode, false);
        assert_eq!(enabled_agents(&app)[..2], [Harness::Pi, Harness::Omp]);
        set_agent_enabled(&mut app, Harness::ClaudeCode, true);
        assert_eq!(enabled_agents(&app)[..2], [Harness::ClaudeCode, Harness::Pi]);
    }

    #[test]
    fn the_last_of_drays_own_stays_on() {
        let mut app = App::bare();
        for agent in AGENTS {
            set_agent_enabled(&mut app, agent, false);
        }
        assert_eq!(enabled_agents(&app), [Harness::Antigravity]);
    }

    #[test]
    fn a_file_with_every_agent_off_offers_them_all() {
        let mut app = App::bare();
        app.prefs.set(OFF, json!(AGENTS));
        assert_eq!(enabled_agents(&app), AGENTS);
    }

    #[test]
    fn an_added_agent_is_offered_where_it_can_run_and_is_left_on() {
        let mut app = App::bare();
        let agent =
            |id: &str, available: bool| json!({ "harness": id, "available": available, "label": "Goose", "acp": {} });
        app.store
            .land_agents(json!([agent("acp:goose", true), agent("acp:gone", false)]));
        let goose: Harness = serde_json::from_value(json!("acp:goose")).unwrap();
        for agent in &AGENTS[1..] {
            set_agent_enabled(&mut app, *agent, false);
        }
        assert_eq!(picker_agents(&app, "local"), [Harness::ClaudeCode, goose]);
        assert_eq!(
            picker_agents(&app, "box"),
            [Harness::ClaudeCode],
            "added on this machine alone"
        );
        assert_eq!(agent_label(&app, goose, "box"), "Goose", "any machine's word will do");
        set_agent_enabled(&mut app, goose, false);
        assert_eq!(picker_agents(&app, "local"), [Harness::ClaudeCode]);
    }

    #[test]
    fn agents_update_themselves_until_told_not_to() {
        let mut app = App::bare();
        assert!(auto_update_agents(&app));
        set_auto_update_agents(&mut app, false);
        assert!(!auto_update_agents(&app));
    }
}
