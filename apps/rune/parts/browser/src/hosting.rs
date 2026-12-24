//! What the server asks of the app that lent it a browser, bar the browser.
//!
//! A server with an app stops answering these itself, so the ones no part keeps
//! yet are answered here: its machine list as it would have been without us.

use std::sync::LazyLock;

use rune::Tx;
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use ui_base::dray_core::machines::{self, Row, Saved};
use ui_base::{Action, App, HostCall, Page};

use dray_proto::{Request, Response, ServerSummary};

static MACHINES: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("machines")
        .enable_all()
        .build()
        .expect("a runtime for the machine list")
});

/// Answers one of the server's questions, or hands back what is not ours.
pub fn host(call: HostCall, app: &mut App, tx: &mut Tx) -> Option<HostCall> {
    match call.cmd.as_str() {
        "request" if call.args["cmd"] != "browser" => match serde_json::from_value::<Request>(call.args.clone()) {
            Ok(request) => drop(MACHINES.spawn(async move {
                let answer = answer(request).await.unwrap_or_else(Response::error);
                call.answer(serde_json::to_value(answer).map_err(|e| e.to_string().into()));
            })),
            Err(e) => call.answer(Err(e.to_string().into())),
        },
        // Nothing here keeps a list of its own to read again.
        "reload_servers" => call.answer(Ok(Value::Null)),
        "island_links" => call.answer(Ok(json!([]))),
        "show_session" => {
            if let Some(session) = call.args["sessionId"].as_str() {
                app.act(Action::Open(session.into()), tx);
                if let Some(handle) = app.handle() {
                    handle.activate("");
                }
            }
            call.answer(Ok(Value::Null));
        }
        "selected_session" => {
            let up = app.window.get().focused && app.nav.page == Page::Task;
            call.answer(Ok(json!(app.nav.session.as_ref().filter(|_| up))));
        }
        _ => return Some(call),
    }
    None
}

/// `machine_list` of the server's own `orchestration.rs`, which is private to it.
async fn answer(request: Request) -> Result<Response, String> {
    let row = match request {
        Request::ListServers => {
            let servers = machines::list().await.into_iter().map(summary).collect();
            return Ok(Response::Servers { servers });
        }
        Request::AddServer(add) => machines::add(add.name, add.address, add.token).await,
        Request::RemoveServer(server) => {
            // Read first: what the app kept of it goes once it is off the list.
            let unfinished = match machines::find(&machines::load().await, &server.name) {
                Ok(saved) => machines::unfinished(&saved.id).await,
                Err(_) => Vec::new(),
            };
            let server = summary(machines::remove(&server.name).await?);
            return Ok(Response::Server {
                server: ServerSummary { unfinished, ..server },
            });
        }
        Request::RenameServer(rename) => machines::rename(&rename.name, &rename.new_name).await,
        Request::SetServerOn(set) => machines::set_on(&set.name, set.on).await,
        other => return Err(format!("{other:?} is not answered here")),
    };
    Ok(Response::Server { server: summary(row?) })
}

fn sandbox(saved: &Saved) -> Option<&'static str> {
    match (&saved.cloud, saved.boat.is_some() || saved.byo.is_some()) {
        (Some(_), _) => Some("cloud"),
        (None, true) => Some("boat"),
        (None, false) => None,
    }
}

fn summary(row: Row) -> ServerSummary {
    let sandbox = sandbox(&row.saved);
    // A sandbox is Linux whether or not it has said so yet.
    let os = row.saved.os.clone().or_else(|| sandbox.map(|_| "linux".into()));
    ServerSummary {
        address: row.saved.address(),
        id: row.saved.id,
        name: row.saved.name,
        status: row.status.into(),
        error: row.error,
        unfinished: Vec::new(),
        os,
        sandbox: sandbox.map(String::from),
    }
}
