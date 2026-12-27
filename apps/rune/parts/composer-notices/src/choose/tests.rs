//! `App.tsx`'s order has no test of its own there. These hold each step of it.

use serde_json::{Value, json};
use ui_base::store::fixture::session_json;

use super::*;
use crate::Failure;
use crate::away::{Boat, Phase, Status};

fn agents() -> Vec<Agent> {
    let agent = |harness: &str, more: Value| {
        let mut a = json!({
            "harness": harness, "available": true, "label": harness, "reason": format!("{harness} isn't installed"),
            "installCommand": null, "docsUrl": null, "loginCommand": "", "loginHint": null, "acp": null,
        });
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let acp = |out: bool| json!({ "acp": { "icon": null, "command": null, "version": null, "stances": [], "signIn": [], "signedOut": out } });
    serde_json::from_value(json!([
        agent("claude_code", json!({})),
        agent("codex", json!({ "available": false })),
        agent("acp:out", acp(true)),
        agent("acp:in", acp(false)),
    ]))
    .expect("agents")
}

fn session(more: Value) -> SessionIndexItem {
    serde_json::from_value(session_json("s", "S", "2026-01-01T00:00:00Z", more)).expect("a session")
}

fn harness(name: &str) -> Harness {
    serde_json::from_value(json!(name)).expect("a harness")
}

fn server(status: Status, phase: Option<Phase>) -> Server {
    Server {
        id: "vps".into(),
        name: "vps".into(),
        on: true,
        status,
        error: None,
        boat: phase.map(|phase| Boat { phase, note: None }),
        cloud: false,
        cloud_bot: false,
        lost: false,
    }
}

fn at(server: Server) -> Reach {
    Reach {
        server: Some(server),
        ..Reach::default()
    }
}

/// The notice's name, over a session (or the new task) sending to `to`.
fn name(item: Option<&SessionIndexItem>, to: &str, turn: Option<&str>, held: &Notices) -> (&'static str, bool) {
    name_at(item, to, turn, held, &Reach::default())
}

fn name_at(
    item: Option<&SessionIndexItem>,
    to: &str,
    turn: Option<&str>,
    held: &Notices,
    reach: &Reach,
) -> (&'static str, bool) {
    let notice = choose(&Facts {
        session: item,
        harness: harness(to),
        agents: &agents(),
        auth_turn: turn,
        held,
        reach,
    });
    let name = match &notice {
        None => "none",
        Some(Notice::ServerOffline(_)) => "offline",
        Some(Notice::AgentMissing(_)) => "missing",
        Some(Notice::LoginExpired { .. }) => "login",
        Some(Notice::CloudFailed(_)) => "failed",
        Some(Notice::Placing(..)) => "placing",
        Some(Notice::CloudUnbuilt(_)) => "unbuilt",
        Some(Notice::Asleep(_)) => "asleep",
        Some(Notice::AcpSignIn { .. }) => "acp",
        Some(Notice::Moving(_)) => "moving",
        Some(Notice::AutoContinue { .. }) => "continue",
    };
    (name, notice.is_some_and(|n| n.blocks()))
}

#[test]
fn a_missing_agent_blocks_a_new_task_and_a_task_moved_onto_it() {
    let held = Notices::default();
    let own = session(json!({}));
    assert_eq!(name(None, "claude_code", None, &held), ("none", false));
    assert_eq!(name(None, "codex", None, &held), ("missing", true));
    assert_eq!(name(Some(&own), "codex", None, &held), ("missing", true));
    // Its own agent already ran.
    let codex = session(json!({ "harness": "codex" }));
    assert_eq!(name(Some(&codex), "codex", None, &held), ("none", false));
}

#[test]
fn a_task_bound_elsewhere_says_nothing_of_an_agent_missing_here() {
    let mut held = Notices::default();
    held.away.cloud_task = true;
    assert_eq!(name(None, "codex", None, &held).0, "none");
    held.away.cloud_task = false;
    held.away.provider = Some("Boat".into());
    assert_eq!(name(None, "codex", None, &held).0, "none");
}

#[test]
fn an_expired_login_goes_once_handled_and_returns_with_the_next_failure() {
    let own = session(json!({}));
    let mut held = Notices::default();
    assert_eq!(name(Some(&own), "claude_code", Some("a"), &held), ("login", true));
    held.login_handled = Some("a".into());
    assert_eq!(name(Some(&own), "claude_code", Some("a"), &held).0, "none");
    assert_eq!(name(Some(&own), "claude_code", Some("b"), &held).0, "login");
}

#[test]
fn an_added_agent_signs_in_without_blocking() {
    let own = session(json!({ "harness": "acp:in" }));
    let mut held = Notices::default();
    assert_eq!(name(None, "acp:in", None, &held).0, "none");
    assert_eq!(name(None, "acp:out", None, &held), ("acp", false));
    assert_eq!(name(Some(&own), "acp:in", Some("a"), &held), ("acp", false));
    held.acp_handled = Some("local:acp:out".into());
    assert_eq!(name(None, "acp:out", None, &held).0, "none");
}

#[test]
fn an_unreachable_server_blocks_a_task_and_never_a_new_one() {
    let held = Notices::default();
    let own = session(json!({ "continueAt": "2026-01-01T15:01:00Z" }));
    for status in [Status::Disconnected, Status::Connecting] {
        let reach = at(server(status, None));
        assert_eq!(
            name_at(Some(&own), "claude_code", Some("a"), &held, &reach),
            ("offline", true)
        );
        assert_eq!(name_at(None, "claude_code", None, &held, &reach).0, "none");
    }
    let reach = at(server(Status::Connected, None));
    assert_eq!(name_at(Some(&own), "claude_code", None, &held, &reach).0, "continue");
    let mut cloud = server(Status::Disconnected, Some(Phase::Stopped));
    cloud.cloud = true;
    assert_eq!(
        name_at(Some(&own), "claude_code", None, &held, &at(cloud)).0,
        "continue"
    );
}

#[test]
fn a_sandboxs_chat_says_its_link_is_lost_and_nothing_before_or_after() {
    let mut app = App::bare();
    app.store.sessions = vec![session(json!({}))];
    app.wire().note_session("s", "box");
    let hears = |app: &mut App, more: Value| {
        let mut info = json!({ "cloud": true, "kind": "boat", "provider": "boat" });
        info.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let list = json!([ui_base::servers::fixture::server_json("box", info)]);
        app.heard_from("local", "servers_changed", list, &mut rune::Tx::default());
        current(app, Some("s"))
    };
    let trying = json!({ "status": "connecting" });
    let failed = json!({ "status": "disconnected", "error": "no answer" });
    // Still connecting, as the app opens.
    assert_eq!(hears(&mut app, trying.clone()), None);
    assert_eq!(hears(&mut app, failed.clone()), None);
    assert_eq!(hears(&mut app, json!({})), None);
    // Its link cut.
    assert_eq!(hears(&mut app, trying.clone()), None);
    let notice = hears(&mut app, failed.clone()).expect("a notice");
    assert!(matches!(&notice, Notice::ServerOffline(s) if s.name == "Boat"));
    // A send is held for a sandbox, as before.
    assert!(!notice.blocks());
    assert_eq!(current(&app, None), None);
    assert!(hears(&mut app, trying.clone()).is_some());
    assert_eq!(hears(&mut app, json!({})), None);
    // Stopped.
    let boat = json!({ "phase": "stopped", "stopsAt": null, "warning": false, "note": null });
    assert_eq!(hears(&mut app, trying), None);
    let stopped = json!({ "status": "disconnected", "error": "Stopped", "boat": boat });
    assert_eq!(hears(&mut app, stopped), None);
}

#[test]
fn a_sleeping_sandbox_blocks_nothing_and_hides_every_notice_that_does() {
    let held = Notices::default();
    let own = session(json!({}));
    for phase in [Phase::Stopped, Phase::Resuming] {
        let reach = at(server(Status::Disconnected, Some(phase)));
        assert_eq!(
            name_at(Some(&own), "claude_code", Some("a"), &held, &reach),
            ("asleep", false)
        );
        assert_eq!(name_at(None, "codex", None, &held, &reach), ("asleep", false));
    }
    let reach = at(server(Status::Disconnected, Some(Phase::Running)));
    assert_eq!(name_at(Some(&own), "claude_code", None, &held, &reach).0, "offline");
}

#[test]
fn cloud_steps_come_before_a_sleeping_sandbox_in_their_order() {
    let own = session(json!({}));
    let reach = at(server(Status::Disconnected, Some(Phase::Stopped)));
    let mut held = Notices::default();
    held.away.cloud_task = true;
    held.away.unbuilt = Some("ada/site".into());
    assert_eq!(name_at(None, "claude_code", None, &held, &reach), ("unbuilt", false));
    held.away.placing = Some(Step::Starting);
    assert_eq!(name_at(None, "claude_code", None, &held, &reach), ("placing", false));
    assert_eq!(name_at(Some(&own), "claude_code", None, &held, &reach).0, "asleep");
    held.away.failure = Some(Failure {
        session: None,
        message: "no".into(),
    });
    assert_eq!(name_at(None, "claude_code", None, &held, &reach), ("failed", false));
    assert_eq!(name_at(Some(&own), "claude_code", None, &held, &reach).0, "asleep");
    held.away.failure = Some(Failure {
        session: Some("s".into()),
        message: "no".into(),
    });
    assert_eq!(name_at(Some(&own), "claude_code", None, &held, &reach).0, "failed");
}

#[test]
fn a_project_started_bare_is_not_asked_about_again() {
    let mut held = Notices::default();
    held.away.cloud_task = true;
    held.away.unbuilt = Some("ada/site".into());
    held.bare_ok = Some("ada/site".into());
    assert_eq!(name(None, "claude_code", None, &held).0, "none");
    held.away.unbuilt = Some("ada/dray".into());
    assert_eq!(name(None, "claude_code", None, &held).0, "unbuilt");
}

#[test]
fn a_picked_agent_is_named_before_the_scheduled_continue() {
    let own = session(json!({ "harness": "codex", "continueAt": "2026-01-01T15:01:00Z", "continueOff": true }));
    let held = Notices::default();
    assert_eq!(name(Some(&own), "claude_code", None, &held), ("moving", false));
    assert_eq!(name(Some(&own), "codex", None, &held), ("continue", false));
}

#[test]
fn only_the_bots_cloud_machine_signs_claude_and_codex_in_from_here() {
    let mut bots = server(Status::Connected, None);
    bots.cloud_bot = true;
    assert!(signs_in_here(Some(&bots), Harness::ClaudeCode));
    assert!(signs_in_here(Some(&bots), Harness::Codex));
    assert!(!signs_in_here(Some(&bots), Harness::Pi));
    assert!(!signs_in_here(None, Harness::ClaudeCode));
}

#[test]
fn a_new_task_is_judged_by_its_projects_machine() {
    let mut app = App::bare();
    let down = json!({ "name": "Studio", "status": "disconnected" });
    app.machines.servers.list = vec![ui_base::servers::fixture::server("vps", down)];
    let at = |app: &App| Reach::of(app, None).active;
    assert_eq!(at(&app), "local");
    app.store.project = Some("dray://vps/repo".into());
    assert_eq!(at(&app), "vps");
    // As in React, no card says a new task's machine is down.
    assert_eq!(current(&app, None), None);
    let agent = serde_json::to_value(app.harness(None)).unwrap();
    let missing = json!([{ "harness": agent, "available": false, "label": "Agent" }]);
    app.store.land_agents_of("vps", missing);
    assert!(matches!(current(&app, None), Some(Notice::AgentMissing(_))));
}

#[test]
fn a_task_on_another_server_is_judged_by_that_servers_link_and_agents() {
    let mut app = App::bare();
    let down = json!({ "name": "Studio", "status": "disconnected" });
    app.machines.servers.list = vec![ui_base::servers::fixture::server("vps", down)];
    app.store.sessions = vec![session(json!({}))];
    assert_eq!(current(&app, Some("s")), None);
    app.wire().note_session("s", "vps");
    assert!(matches!(current(&app, Some("s")), Some(Notice::ServerOffline(s)) if s.name == "Studio"));
    app.machines.servers.list[0].status = ui_base::dray_core::servers::ServerStatus::Connected;
    app.store.picked.insert("s".into(), harness("codex"));
    app.store.land_agents(serde_json::to_value(Vec::<()>::new()).unwrap());
    assert_eq!(current(&app, Some("s")), Some(Notice::Moving(harness("codex"))));
    let missing = json!([{ "harness": "codex", "available": false, "label": "Codex" }]);
    app.store.land_agents_of("vps", missing);
    assert!(matches!(current(&app, Some("s")), Some(Notice::AgentMissing(_))));
}
