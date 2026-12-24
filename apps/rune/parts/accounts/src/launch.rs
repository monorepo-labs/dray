//! Sign-ins that run in a terminal. The app opens it itself, on the reader's
//! own screen; no server can.

use dray_core::harness::Harness;
use ui_base::{App, Reply, Value, error_text, json};

use crate::machines::{self, LOCAL, call_on};

/// `GH_LOGIN` in the core. Without `workflow` GitHub refuses an agent's push to
/// CI files.
const GH_LOGIN: &str = "gh auth login --hostname github.com --git-protocol https --web --scopes workflow";

/// One agent's way in, named by ids the core looks its command up by.
pub struct Login {
    pub harness: Harness,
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
    let args = json!({ "harness": harness, "provider": provider, "auth": auth, "cwd": cwd });
    here(app, "run_agent_login", args, land, move || {
        dray_core::accounts::run_agent_login(harness, provider, auth, cwd)
    });
}

/// Opens a terminal on this machine with the core's own `run`. A snapshot
/// answers `cmd` from its fixtures.
fn here<F: Future<Output = Ran>>(
    app: &mut App,
    cmd: &'static str,
    args: Value,
    land: impl FnOnce(&mut App, Ran) + Send + 'static,
    run: impl FnOnce() -> F + Send + 'static,
) {
    let Some(handle) = app.handle() else {
        return app_side(app, cmd, args, String::new(), land);
    };
    std::thread::spawn(move || {
        let ran = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|runtime| runtime.block_on(run()));
        handle.update(move |app, _| land(app, ran));
    });
}

/// `gh auth login`, in a terminal.
pub fn gh_login(app: &mut App, server: &str, land: impl FnOnce(&mut App, Ran) + Send + 'static) {
    if server == LOCAL {
        return here(app, "run_gh_login", json!({ "server": null }), land, || {
            dray_core::servers::run_gh_login(None)
        });
    }
    let why = format!(
        "Dray can't open a terminal for this yet. Run {GH_LOGIN} on {} yourself.",
        machines::name(app, server)
    );
    app_side(app, "run_gh_login", json!({ "server": server }), why, land);
}

/// What the Tauri app answers itself, whichever server it is about: the terminal
/// opens on this machine. For a server it needs the core's own connections, which
/// this app doesn't hold yet, so here it says `why` instead. A snapshot answers
/// it from its fixtures.
fn app_side(
    app: &mut App,
    cmd: &'static str,
    args: Value,
    why: String,
    land: impl FnOnce(&mut App, Ran) + Send + 'static,
) {
    if app.handle().is_some() {
        return land(app, Err(why));
    }
    let said = |reply: Reply| reply.map(drop).map_err(|e| error_text(&e));
    call_on(app, LOCAL, cmd, args, move |app, reply| land(app, said(reply)));
}
