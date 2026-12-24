//! Sign-ins that run in a terminal. The app opens it itself, on the reader's
//! own screen; no server can.

use ui_base::{App, Reply, error_text, json};

use crate::data::MACHINE;
use crate::machines::{LOCAL, call_on};

/// One agent's way in, named by ids the core looks its command up by.
pub struct Login {
    pub harness: String,
    pub provider: Option<String>,
    pub auth: String,
    pub cwd: String,
}

type Ran = Result<(), String>;

pub fn agent_login(app: &mut App, server: &str, login: Login, land: impl FnOnce(&mut App, Ran) + Send + 'static) {
    let Login {
        harness,
        provider,
        auth,
        cwd,
    } = login;
    if server != LOCAL {
        let args = json!({ "server": server, "harness": harness, "provider": provider, "auth": auth });
        return app_side(app, server, "run_server_login", args, land);
    }
    let Some(handle) = app.handle() else {
        let args = json!({ "harness": harness, "provider": provider, "auth": auth, "cwd": cwd });
        return app_side(app, server, "run_agent_login", args, land);
    };
    std::thread::spawn(move || {
        let run = || {
            let harness = serde_json::from_value(harness.into()).map_err(|e| e.to_string())?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            runtime.block_on(dray_core::accounts::run_agent_login(harness, provider, auth, cwd))
        };
        let ran = run();
        handle.update(move |app, _| land(app, ran));
    });
}

/// `gh auth login`, in a terminal.
pub fn gh_login(app: &mut App, server: &str, land: impl FnOnce(&mut App, Ran) + Send + 'static) {
    let on = (server != LOCAL).then_some(server);
    app_side(app, server, "run_gh_login", json!({ "server": on }), land);
}

/// What the Tauri app answers itself and the core keeps behind its `desktop`
/// feature. A snapshot answers it from its fixtures; here it cannot run yet.
fn app_side(
    app: &mut App,
    server: &str,
    cmd: &'static str,
    args: ui_base::Value,
    land: impl FnOnce(&mut App, Ran) + Send + 'static,
) {
    let said = |reply: Reply| reply.map(drop).map_err(|e| error_text(&e));
    if app.handle().is_none() || server != LOCAL {
        return call_on(app, server, cmd, args, move |app, reply| land(app, said(reply)));
    }
    let why = format!("Dray can't open a terminal for this yet. Run gh auth login on this {MACHINE} yourself.");
    land(app, Err(why));
}
