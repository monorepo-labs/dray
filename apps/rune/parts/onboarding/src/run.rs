//! What setup runs in a terminal. The app opens it itself, on the reader's own
//! screen: the server may be a background job with none to open one on.

use std::future::Future;

use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::{accounts, agent_updates, github, servers};
use ui_base::{App, Reply, Value, Work};

/// The work behind `cmd`, where it is one of these.
pub fn answer(cmd: &str, args: &Value, app: &App) -> Option<Work> {
    // A snapshot answers from its fixtures.
    app.handle()?;
    let harness = || serde_json::from_value::<Harness>(args["harness"].clone()).ok();
    match cmd {
        "run_agent_login" => {
            let harness = harness()?;
            let provider = args["provider"].as_str().map(str::to_string);
            let auth = args["auth"].as_str()?.to_string();
            let cwd = args["cwd"].as_str().unwrap_or_default().to_string();
            Some(waited(accounts::run_agent_login(harness, provider, auth, cwd)))
        }
        "install_agent_in_terminal" => Some(waited(agent_updates::install_agent_in_terminal(harness()?))),
        "run_gh_login" => Some(waited(servers::run_gh_login(None))),
        "install_gh_in_terminal" => Some(waited(github::install_gh_in_terminal())),
        _ => None,
    }
}

fn waited(work: impl Future<Output = Result<(), String>> + Send + 'static) -> Work {
    Box::new(move || -> Reply {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| Value::from(e.to_string()))?;
        runtime.block_on(work).map(|()| Value::Null).map_err(Value::from)
    })
}
