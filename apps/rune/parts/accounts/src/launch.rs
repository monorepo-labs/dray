//! Sign-ins that run in a terminal. The app opens it itself, on the reader's
//! own screen; no server can.

use ui_base::{App, Reply, error_text, json};

use crate::data::MACHINE;
use crate::machines::{self, LOCAL, call_on};

/// `GH_LOGIN` in the core. Without `workflow` GitHub refuses an agent's push to
/// CI files.
const GH_LOGIN: &str = "gh auth login --hostname github.com --git-protocol https --web --scopes workflow";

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
        let why = format!(
            "Dray can't open a terminal on {} yet. Run the command there yourself.",
            machines::name(app, server)
        );
        return app_side(app, "run_server_login", args, why, land);
    }
    let Some(handle) = app.handle() else {
        let args = json!({ "harness": harness, "provider": provider, "auth": auth, "cwd": cwd });
        return app_side(app, "run_agent_login", args, String::new(), land);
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
    let place = match on {
        Some(_) => machines::name(app, server),
        None => format!("this {MACHINE}"),
    };
    let why = format!("Dray can't open a terminal for this yet. Run {GH_LOGIN} on {place} yourself.");
    app_side(app, "run_gh_login", json!({ "server": on }), why, land);
}

/// What the Tauri app answers itself, whichever server it is about: the terminal
/// opens on this machine. The core keeps it behind its `desktop` feature, so
/// here it says `why` instead. A snapshot answers it from its fixtures.
fn app_side(
    app: &mut App,
    cmd: &'static str,
    args: ui_base::Value,
    why: String,
    land: impl FnOnce(&mut App, Ran) + Send + 'static,
) {
    if app.handle().is_some() {
        return land(app, Err(why));
    }
    let said = |reply: Reply| reply.map(drop).map_err(|e| error_text(&e));
    call_on(app, LOCAL, cmd, args, move |app, reply| land(app, said(reply)));
}
