//! What this machine's server asks the app about the connections, once the app
//! has offered to answer: `dray machine`, whose list the app holds in memory,
//! and the Cloud machines only the app can start.
//!
//! A copy of the desktop app's `answer_host` and `server_list`
//! (`orchestration.rs`), which are behind its `desktop` feature.

use std::time::Duration;

use dray_core::servers::{self, ServerInfo, ServerKind, ServerStatus};
use dray_core::{machines, ssh};
use dray_proto::{AddServer, RenameServer, Request, Response, ServerSummary, SetServerOn};
use serde_json::{Value, json};
use tokio::time::Instant;
use ui_wire::Reply;

/// What the app answers here. The rest of a server's questions are the parts'.
pub(crate) const ANSWERED: &[&str] = &[
    "request",
    "reload_servers",
    "island_links",
    "start_cloud_machine",
    "drop_cloud_machine",
    "extend_boat",
];

pub(crate) async fn answer(cmd: &str, args: Value) -> Reply {
    let text = |key: &str| args[key].as_str().map(str::to_string);
    let wants = |key: &str| text(key).ok_or_else(|| format!("{cmd} wants an {key}"));
    match cmd {
        "request" => {
            let request = serde_json::from_value(args).map_err(|e| e.to_string())?;
            let response = list(request).await.unwrap_or_else(Response::error);
            serde_json::to_value(response).map_err(|e| e.to_string().into())
        }
        "reload_servers" => {
            servers::reload().await;
            Ok(Value::Null)
        }
        "island_links" => Ok(json!(servers::island_links())),
        "start_cloud_machine" => {
            let (repo, kind) = (text("repo"), text("kind"));
            if repo.is_none() && kind.as_deref() != Some("bot") {
                return Err("start_cloud_machine wants a repo".into());
            }
            // One naming no size, a bot's say, gets what Settings keeps for them.
            let size = match text("size") {
                Some(size) => Some(size),
                None => servers::cloud_bot_size().await,
            };
            let id = servers::start_cloud_machine(repo, text("org"), size, kind, text("task")).await?;
            Ok(id.into())
        }
        "drop_cloud_machine" => Ok(servers::drop_cloud_machine(wants("id")?).await?.into()),
        "extend_boat" => {
            let minutes = args["minutes"].as_u64().and_then(|m| u32::try_from(m).ok());
            let minutes = minutes.ok_or("extend_boat wants minutes")?;
            Ok(servers::extend_boat(wants("id")?, minutes).await?.into())
        }
        _ => Err(format!("the app does not answer {cmd}").into()),
    }
}

/// `dray machine`, through Settings' own commands, so the CLI is refused
/// exactly where the Add dialog would be.
async fn list(request: Request) -> Result<Response, String> {
    let server = match request {
        Request::ListServers => {
            let servers = servers::list_servers().into_iter().map(summarize).collect();
            return Ok(Response::Servers { servers });
        }
        Request::AddServer(add) => summarize(self::add(add).await?),
        Request::RemoveServer(server) => remove(&server.name).await?,
        Request::RenameServer(rename) => summarize(self::rename(rename).await?),
        Request::SetServerOn(set) => summarize(set_on(set).await?),
        other => return Err(format!("{other:?} is not answered here")),
    };
    Ok(Response::Server { server })
}

async fn add(add: AddServer) -> Result<ServerInfo, String> {
    let name = Some(add.name);
    if let Some(token) = add.token {
        return servers::add_server(add.address, token, name, None).await;
    }
    // The whole login, port and user included: `[box]:2222` is the key the add
    // needs trusted, not `box`'s.
    let login = ssh::parse(&add.address).map_or_else(|_| add.address.clone(), |t| t.line());
    let added = servers::add_ssh_server(add.address, name, None).await;
    added.map_err(|f| machines::explain(f, &login))
}

/// By name, or by id where two servers share one. An id wins outright, or a
/// server renamed to another's id would make the cure ambiguous too.
fn find(list: Vec<ServerInfo>, name: &str) -> Result<ServerInfo, String> {
    if let Some(server) = list.iter().find(|s| s.id == name) {
        return Ok(server.clone());
    }
    let mut matches: Vec<_> = list.into_iter().filter(|s| s.name == name).collect();
    match matches.len() {
        0 => Err(format!("no server named {name}")),
        1 => Ok(matches.remove(0)),
        n => {
            let ids: Vec<_> = matches.iter().map(|s| s.id.as_str()).collect();
            Err(format!(
                "{n} servers are named {name} — name one by id: {}",
                ids.join(", ")
            ))
        }
    }
}

fn current(id: &str) -> Result<ServerInfo, String> {
    let mut list = servers::list_servers().into_iter();
    list.find(|s| s.id == id)
        .ok_or_else(|| "the server was removed meanwhile".into())
}

/// Takes the token with it.
async fn remove(name: &str) -> Result<ServerSummary, String> {
    let server = find(servers::list_servers(), name)?;
    // Before the removal, which deletes the list it is read from.
    let unfinished = machines::unfinished(&server.id).await;
    servers::remove_server(server.id.clone()).await?;
    Ok(ServerSummary {
        unfinished,
        ..summarize(server)
    })
}

async fn rename(rename: RenameServer) -> Result<ServerInfo, String> {
    let id = find(servers::list_servers(), &rename.name)?.id;
    servers::rename_server(id.clone(), rename.new_name).await?;
    current(&id)
}

/// On waits for the attempt to settle, so `dray machine connect` answers
/// whether it connected. A whole SSH connect is capped at 45s; past that the
/// answer is the row as it stands.
async fn set_on(set: SetServerOn) -> Result<ServerInfo, String> {
    let id = find(servers::list_servers(), &set.name)?.id;
    servers::set_server_on(id.clone(), set.on).await?;
    let deadline = Instant::now() + Duration::from_secs(50);
    while set.on && current(&id)?.status == ServerStatus::Connecting && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    current(&id)
}

fn summarize(server: ServerInfo) -> ServerSummary {
    let status = json!(server.status);
    let (os, sandbox) = match server.kind {
        ServerKind::Mac => (Some("macos"), None),
        ServerKind::Linux => (Some("linux"), None),
        ServerKind::Windows => (Some("windows"), None),
        ServerKind::Boat => (Some("linux"), Some("boat")),
        ServerKind::Cloud => (Some("linux"), Some("cloud")),
        ServerKind::Server => (None, None),
    };
    ServerSummary {
        id: server.id,
        name: server.name,
        address: server.ssh.unwrap_or(server.url),
        status: if server.on {
            status.as_str().unwrap_or_default().into()
        } else {
            "off".into()
        },
        error: server.error,
        unfinished: Vec::new(),
        os: os.map(str::to_string),
        sandbox: sandbox.map(str::to_string),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::server;

    #[test]
    fn a_server_goes_by_its_name_or_by_its_id_where_two_share_one() {
        let named = |id: &str, name: &str| server(id, json!({ "name": name }));
        let list = || vec![named("a", "box"), named("b", "box"), named("c", "vps"), named("d", "a")];
        let id = |name: &str| find(list(), name).map(|s| s.id);
        assert_eq!(id("vps").unwrap(), "c");
        assert_eq!(id("a").unwrap(), "a", "an id wins over another's name");
        assert_eq!(id("nas").unwrap_err(), "no server named nas");
        assert_eq!(id("box").unwrap_err(), "2 servers are named box — name one by id: a, b");
    }

    #[test]
    fn a_server_turned_off_says_so_whatever_its_connection_last_did() {
        let said = |more| summarize(server("a", more));
        assert_eq!(said(json!({ "status": "disconnected" })).status, "disconnected");
        assert_eq!(said(json!({ "on": false, "status": "disconnected" })).status, "off");
        let boat = said(json!({ "kind": "boat", "ssh": "ssh dray-sandbox" }));
        assert_eq!(
            (boat.os.as_deref(), boat.sandbox.as_deref()),
            (Some("linux"), Some("boat"))
        );
        assert_eq!(boat.address, "ssh dray-sandbox");
    }

    #[tokio::test]
    async fn a_question_missing_what_it_needs_is_refused_in_words() {
        for (cmd, args, why) in [
            ("start_cloud_machine", json!({}), "start_cloud_machine wants a repo"),
            ("extend_boat", json!({ "id": "a" }), "extend_boat wants minutes"),
            ("drop_cloud_machine", json!({}), "drop_cloud_machine wants an id"),
            ("dance", json!({}), "the app does not answer dance"),
        ] {
            assert_eq!(answer(cmd, args).await.unwrap_err(), why);
        }
    }
}
