//! What each button does.

use std::time::Duration;

use rune::Tx;
use serde_json::{Value, json};
use ui_base::dray_core::harness::Harness;
use ui_base::store::Agent;
use ui_base::store::terminals::NEW_TASK_ROW;
use ui_base::store::{LOCAL, server_of_path};
use ui_base::{Action, App, Reply, TermAct, View, error_text};

use crate::away::Reach;
use crate::choose::signs_in_here;
use crate::{Notices, Shown};

/// `useCopied`'s own.
const COPIED: Duration = Duration::from_millis(1600);
const FAILED: Duration = Duration::from_millis(4000);

/// Terminal.app on a Mac; elsewhere the reader's own, which has no one name.
pub const TERMINAL: &str = if cfg!(target_os = "macos") {
    "Terminal"
} else {
    "a terminal"
};

fn held(app: &mut App) -> &mut Notices {
    app.part_mut::<Notices>()
}

/// The notice left the screen, and what only it knew went with it.
pub fn gone(app: &mut App, _: &mut Tx) {
    let held = held(app);
    held.shown = Shown::default();
    held.gone += 1;
}

/// Copies an install command, and says so for a moment.
pub fn copy_install(tx: &mut Tx, command: String) {
    tx.copy_then(command, |app: &mut App, result, _| {
        if let Err(e) = result {
            return log::warn!("could not copy: {e:?}");
        }
        let held = held(app);
        held.shown.copied = true;
        held.copies += 1;
        let mine = held.copies;
        app.after(COPIED, move |app, _| {
            let held = self::held(app);
            held.shown.copied &= held.copies != mine;
        });
    });
}

/// Copies a login command. Taking it is taking the cure.
pub fn copy_login(tx: &mut Tx, command: String, turn: String) {
    tx.copy_then(command, move |app: &mut App, result, _| match result {
        Ok(()) => held(app).login_handled = Some(turn),
        Err(e) => log::warn!("could not copy: {e:?}"),
    });
}

/// The system's browser, not the task's: an install guide is no part of the work.
pub fn open_guide(tx: &mut Tx, url: &str) {
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open the install guide: {e:?}");
    }
}

/// Opens the agent's login. A launch that fails keeps the block, since the
/// reader has not been handed the cure yet.
pub fn log_in(app: &mut App, harness: Harness, cwd: String, turn: String) {
    let server = server_of_path(&cwd).to_string();
    if signs_in_here(Reach::at(app, server.clone()).server.as_ref(), harness) {
        held(app).signing_in = true;
        return;
    }
    let on_screen = held(app).gone;
    let land = move |app: &mut App, reply: Reply, _: &mut Tx| {
        let Err(e) = reply else {
            let held = held(app);
            held.shown.login_error = None;
            held.login_handled = Some(turn);
            return;
        };
        let said = e.as_str().map(str::to_string);
        let held = held(app);
        if held.gone != on_screen {
            return;
        }
        held.shown.login_error = Some(said.unwrap_or_else(|| format!("Could not open {TERMINAL}.")));
        held.failures += 1;
        let mine = held.failures;
        app.after(FAILED, move |app, _| {
            let held = self::held(app);
            if held.failures == mine {
                held.shown.login_error = None;
            }
        });
    };
    if server == LOCAL {
        open_login_terminal(app, harness, cwd, land);
    } else {
        // Its folder is only there, so its login is a terminal logged in to it.
        app.call(
            "run_server_login",
            json!({ "server": server, "harness": harness }),
            land,
        );
    }
}

/// The core opens it from this process: the server may be a background job
/// with no screen to open one on.
fn open_login_terminal(
    app: &mut App,
    harness: Harness,
    cwd: String,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    let Some(handle) = app.handle() else {
        return app.call("open_login_terminal", json!({ "harness": harness, "cwd": cwd }), land);
    };
    std::thread::spawn(move || {
        let opened = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| rt.block_on(ui_base::dray_core::apps::open_login_terminal(harness, cwd)));
        let reply = opened.map(|()| Value::Null).map_err(Value::from);
        handle.update(move |app, tx| land(app, reply, tx));
    });
}

/// Puts the notice away: taken, or nothing Dray can run.
pub fn acp_handled(app: &mut App, turn: Option<String>, key: Option<String>) {
    let held = held(app);
    if turn.is_some() {
        held.login_handled = turn;
    }
    held.acp_handled = key;
}

/// Signs an added agent in by its own way: a terminal on its machine where it
/// has one, else by asking the agent.
pub fn acp_sign_in(app: &mut App, agent: &Agent, session: Option<String>, turn: Option<String>, key: Option<String>) {
    let (Harness::Acp(id), Some(method)) = (agent.harness, crate::view::method(agent)) else {
        return;
    };
    let row = session.clone().unwrap_or_else(|| NEW_TASK_ROW.into());
    let home = session.is_none();
    let server = Reach::of(app, session.as_deref()).active;
    let tab = (method.kind == "terminal").then(|| app.store.new_terminal(&row, &server, home, None));
    let held = held(app);
    held.shown.acp_busy = true;
    held.shown.acp_error = None;
    let on_screen = held.gone;
    let n = tab.as_ref().map(|t| t.n);
    let args = json!({ "id": id, "method": method.id, "row": n.map(|_| &row), "home": home, "n": n });
    app.call_to(Some(&server), "acp_agent_sign_in", args, move |app, reply, tx| {
        let held = self::held(app);
        let here = held.gone == on_screen;
        held.shown.acp_busy &= !here;
        if let Err(e) = reply {
            if here {
                held.shown.acp_error = Some(error_text(&e));
            }
            return;
        }
        if let Some(tab) = tab {
            app.act(Action::Terminal(TermAct::Open(row, tab)), tx);
            if session.is_some() && app.nav.session == session {
                app.act(Action::Show(View::Terminal), tx);
            }
        }
        acp_handled(app, turn, key);
    });
}

/// Asks for something the row's own next state answers, so a failure is only logged.
pub fn ask(app: &mut App, cmd: &'static str, args: Value) {
    app.call(cmd, args, move |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("{cmd}: {}", error_text(&e));
        }
    });
}

/// React's bug, kept: a notice sits inside the composer's form and its buttons
/// have no `type`, so one still there once pressed also sends what is typed.
pub fn submit(app: &mut App, tx: &mut Tx) {
    app.act(Action::Submit, tx);
}

/// Sends again what a failed step left in the composer.
pub fn retry(app: &mut App, tx: &mut Tx) {
    held(app).away.failure = None;
    submit(app, tx);
}

pub fn dismiss_failure(app: &mut App) {
    held(app).away.failure = None;
}

/// Starts on a bare machine, and asks no more about this project.
pub fn start_anyway(app: &mut App, slug: String, tx: &mut Tx) {
    held(app).bare_ok = Some(slug);
    retry(app, tx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choose::{Notice, current};
    use ui_base::fixture;
    use ui_base::store::fixture::{event_json, session_json};

    fn app(answers: &[(&str, Value)]) -> App {
        let mut app = App::bare();
        app.answers(answers);
        fixture::world(&mut app);
        app.store
            .land_agents(serde_json::from_str(include_str!("../fixtures/agents.json")).expect("agents"));
        app
    }

    fn fail_auth(app: &mut App) {
        let read = session_json("idle", "idle", "2026-01-01T11:00:00Z", json!({ "events": [] }));
        app.store.land_transcript("idle", Ok(read));
        let turn = json!({ "type": "turn_completed", "status": "error", "authFailed": true });
        app.store.event("agent_event", &event_json("idle", "t1", 1, turn));
    }

    fn press_log_in(app: &mut App) {
        log_in(app, Harness::ClaudeCode, "/repo".into(), "t1".into());
    }

    #[test]
    fn a_login_that_opened_clears_the_notice() {
        let mut app = app(&[("open_login_terminal", Value::Null)]);
        fail_auth(&mut app);
        assert!(current(&app, Some("idle")).is_some_and(|n| n.blocks()));
        press_log_in(&mut app);
        assert_eq!(current(&app, Some("idle")), None);
    }

    #[test]
    fn a_login_that_did_not_keeps_the_notice_and_says_why() {
        let mut app = app(&[]);
        fail_auth(&mut app);
        press_log_in(&mut app);
        assert!(matches!(current(&app, Some("idle")), Some(Notice::LoginExpired { .. })));
        let why = held(&mut app).shown.login_error.clone();
        assert_eq!(why.as_deref(), Some("no fixture for `open_login_terminal`"));
    }

    #[test]
    fn a_failure_leaves_with_its_notice() {
        let mut app = app(&[]);
        fail_auth(&mut app);
        press_log_in(&mut app);
        gone(&mut app, &mut Tx::default());
        assert_eq!(held(&mut app).shown.login_error, None);
        assert!(matches!(current(&app, Some("idle")), Some(Notice::LoginExpired { .. })));
    }

    #[test]
    fn a_task_on_another_server_logs_in_there() {
        let mut app = app(&[("run_server_login", Value::Null)]);
        fail_auth(&mut app);
        let cwd = "dray://vps/repo".to_string();
        log_in(&mut app, Harness::ClaudeCode, cwd, "t1".into());
        assert_eq!(held(&mut app).login_handled.as_deref(), Some("t1"));
    }

    #[test]
    fn an_added_agents_terminal_opens_on_its_task() {
        let mut app = app(&[("acp_agent_sign_in", json!({ "command": "agent login" }))]);
        app.nav.page = ui_base::Page::Task;
        app.nav.session = Some("idle".into());
        app.store.picked.insert("idle".into(), Harness::Acp("cursor"));
        let Some(Notice::AcpSignIn { agent, turn, key }) = current(&app, Some("idle")) else {
            panic!("no sign-in notice");
        };
        acp_sign_in(&mut app, &agent, Some("idle".into()), turn, key);
        assert_eq!(app.nav.view, ui_base::View::Terminal);
        assert!(!held(&mut app).shown.acp_busy);
        assert_eq!(
            current(&app, Some("idle")),
            Some(Notice::Moving(Harness::Acp("cursor")))
        );
    }

    #[test]
    fn a_refused_sign_in_keeps_the_notice_and_says_why() {
        let mut app = app(&[]);
        app.store.controls.harness = Harness::Acp("cursor");
        let Some(Notice::AcpSignIn { agent, turn, key }) = current(&app, None) else {
            panic!("no sign-in notice");
        };
        acp_sign_in(&mut app, &agent, None, turn, key);
        assert!(!held(&mut app).shown.acp_busy);
        assert!(held(&mut app).shown.acp_error.is_some());
        assert!(matches!(current(&app, None), Some(Notice::AcpSignIn { .. })));
    }

    #[test]
    fn starting_anyway_drops_the_failure_and_the_question() {
        let mut app = app(&[]);
        let away = &mut held(&mut app).away;
        away.cloud_task = true;
        away.unbuilt = Some("ada/site".into());
        away.failure = Some(crate::Failure {
            session: None,
            message: "no".into(),
        });
        start_anyway(&mut app, "ada/site".into(), &mut Tx::default());
        assert_eq!(current(&app, None), None);
    }
}
