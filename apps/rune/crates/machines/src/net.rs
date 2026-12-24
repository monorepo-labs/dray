//! The connections themselves: the core's `servers`, run on threads of their own.

use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};
use std::time::Duration;

use crate::asked;
use dray_core::servers::{self as core, LOCAL, ServerInfo};
use dray_core::sink::Sink;
use dray_core::ssh;
use futures::FutureExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use ui_wire::{Address, Done, Remotes, Reply, Wire};

/// The longest a launch waits for the saved servers, which are only read off the disk.
const READ: Duration = Duration::from_secs(2);

/// The way to every other machine's server. One per process, since the core
/// keeps its list in a static.
#[derive(Clone)]
pub struct Net {
    runtime: Arc<Runtime>,
    /// The saved servers were read as this started.
    listed: bool,
}

impl Net {
    /// Connects to every remote on `DRAY_HOME`'s list and gives `wire` the way
    /// to them. What they say comes out of the wire like This Mac's own, and so
    /// does what changes about the connections.
    ///
    /// Again, for an app that reloads: the connections stay, and each opens
    /// afresh, so its server says over to the new `wire` what it holds.
    pub fn start(wire: &Wire) -> Net {
        static STARTED: OnceLock<(Net, Arc<Mutex<Wire>>)> = OnceLock::new();
        if let Some((net, told)) = STARTED.get() {
            *told.lock().unwrap_or_else(PoisonError::into_inner) = wire.clone();
            net.answer_for(wire);
            net.runtime.spawn(async { core::reconnect_servers() });
            return net.clone();
        }
        dray_core::install_tls();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("servers")
            .enable_all()
            .build()
            .expect("could not start the servers' runtime");
        let mut net = Net {
            runtime: Arc::new(runtime),
            listed: false,
        };
        net.answer_for(wire);
        let told = Arc::new(Mutex::new(wire.clone()));
        let hears = told.clone();
        let spare = net.runtime.handle().clone();
        let sink = Sink::new(move |name, mut payload| {
            let to = hears.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if name != "server_event" {
                return to.deliver(LOCAL, name, payload);
            }
            let server = payload["server"].as_str().unwrap_or(LOCAL).to_string();
            // The core keeps a line of its own to This Mac's server, whose
            // events the wire has from its own.
            if server != LOCAL {
                let event = payload["event"].as_str().unwrap_or_default().to_string();
                to.deliver(&server, &event, payload["payload"].take());
            } else if payload["event"] == "live_state" {
                // So no chat's words are sent down both lines.
                let none = json!({ "sessions": [] });
                spare.spawn(core::server_invoke(server, "set_open_chats".into(), none, None));
            }
        });
        // Waited for, so the app can name its servers before any list of tasks is
        // in. One missing from there reads as a machine whose tasks are gone,
        // and what is kept here for them would be deleted.
        let (send, read) = mpsc::channel();
        net.runtime.spawn(async move {
            core::start(sink).await;
            let _ = send.send(());
        });
        net.listed = read.recv_timeout(READ).is_ok();
        // By a reload the list has long been read.
        let again = Net {
            listed: true,
            ..net.clone()
        };
        let _ = STARTED.set((again, told));
        net
    }

    /// Has `wire` reach the other servers, and ask about them, through this.
    fn answer_for(&self, wire: &Wire) {
        wire.reach(Arc::new(self.clone()));
        for cmd in ANSWERED_HERE {
            let runtime = self.runtime.handle().clone();
            wire.answer(cmd, move |args, done| {
                runtime.spawn(async move { done(answer(cmd, args).await) });
            });
        }
    }

    /// Every saved server as this started, connected or not. `None` where they
    /// could not be read in time, and `list_servers` answers later.
    pub fn saved(&self) -> Option<Vec<ServerInfo>> {
        self.listed.then(core::list_servers)
    }

    /// Whether a question of this machine's server is about the connections.
    pub fn answers(cmd: &str) -> bool {
        asked::ANSWERED.contains(&cmd)
    }

    /// Answers one that is.
    pub fn asked(&self, cmd: String, args: Value, done: Done) {
        self.runtime.spawn(async move { done(asked::answer(&cmd, args).await) });
    }

    /// Runs `then` in `wait`, on some other thread.
    pub fn after(&self, wait: Duration, then: impl FnOnce() + Send + 'static) {
        self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            then();
        });
    }
}

impl Remotes for Net {
    fn call(&self, server: &str, ticket: u64, cmd: &str, args: Value, done: Done) {
        let (server, cmd) = (server.to_string(), cmd.to_string());
        let mut call = Box::pin(core::server_invoke(server, cmd, args, Some(ticket.to_string())));
        // Sent here, where the calls are made, since keys typed in a terminal and
        // the open chats must arrive in order. A thread then waits for the answer.
        let _in = self.runtime.enter();
        match call.as_mut().now_or_never() {
            Some(reply) => self.runtime.spawn(async move { done(reply) }),
            None => self.runtime.spawn(async move { done(call.await) }),
        };
    }

    fn cancel(&self, _: &str, ticket: u64) {
        core::server_cancel(ticket.to_string());
    }

    fn address(&self, server: &str) -> Result<Address, String> {
        let (base, token, via) = core::http_base(server)?;
        let via = via.into_iter().next().map(|(_, machine)| machine);
        Ok(Address { base, token, via })
    }
}

/// A command's answer as the wire would carry it.
trait IntoReply {
    fn into_reply(self) -> Reply;
}

struct Said<T>(T);

impl<T: Serialize> IntoReply for Said<T> {
    fn into_reply(self) -> Reply {
        serde_json::to_value(self.0).map_err(|e| e.to_string().into())
    }
}

impl<T: Serialize, E: Serialize> IntoReply for Result<T, E> {
    fn into_reply(self) -> Reply {
        match self {
            Ok(ok) => Said(ok).into_reply(),
            Err(e) => Err(Said(e).into_reply().unwrap_or_else(|e| e)),
        }
    }
}

macro_rules! table {
    ($( $name:ident ( $($arg:ident : $ty:ty),* ) => $call:expr ;)*) => {
        /// The commands the connections answer themselves, as the React app's
        /// `APP_COMMANDS` names them.
        const ANSWERED_HERE: &[&str] = &[$(stringify!($name)),*];

        async fn answer(cmd: &str, args: Value) -> Reply {
            let args = if args.is_null() { json!({}) } else { args };
            match cmd {
                $(stringify!($name) => {
                    #[derive(Deserialize)]
                    #[serde(rename_all = "camelCase")]
                    #[allow(non_camel_case_types)]
                    struct $name { $($arg: $ty),* }
                    let $name { $($arg),* } = serde_json::from_value(args)
                        .map_err(|e| format!("invalid arguments to {cmd}: {e}"))?;
                    $call.into_reply()
                })*
                _ => Err(format!("unknown command {cmd}").into()),
            }
        }
    };
}

table! {
    list_servers() => Said(core::list_servers());
    local_server() => Said(core::local_server());
    add_server(url: String, token: String, name: Option<String>, ticket: Option<String>) => core::add_server(url, token, name, ticket).await;
    add_ssh_server(line: String, name: Option<String>, ticket: Option<String>) => core::add_ssh_server(line, name, ticket).await;
    cancel_add_server(ticket: String) => { core::cancel_add_server(ticket); Said(()) };
    remove_server(id: String) => core::remove_server(id).await;
    server_unfinished(id: String) => Said(core::server_unfinished(id).await);
    rename_server(id: String, name: String) => core::rename_server(id, name).await;
    set_server_on(id: String, on: bool) => core::set_server_on(id, on).await;
    set_server_address(id: String, url: String) => core::set_server_address(id, url).await;
    reconnect_servers() => { core::reconnect_servers(); Said(()) };
    save_server_cache(server: String, cache: Value) => core::save_server_cache(server, cache).await;
    server_caches() => Said(core::server_caches().await);
    trust_host_key(line: String, fingerprint: String) => core::trust_host_key(line, fingerprint).await;
    survey_server(line: String) => core::survey_server(line).await;
    install_on_server(line: String, picks: Vec<String>) => core::install_on_server(line, picks).await;
    run_server_login(server: String, harness: dray_core::harness::Harness, provider: Option<String>, auth: Option<String>) => core::run_server_login(server, harness, provider, auth).await;
    run_gh_login(server: Option<String>) => core::run_gh_login(server).await;
    update_server(server: String) => core::update_server(server).await;
    restart_server_now(server: String) => core::restart_server_now(server).await;
    servers_behind(beta: bool) => Said(core::servers_behind(beta).await);
    set_server_beta(id: String, beta: bool) => core::set_server_beta(id, beta).await;
    ignore_server_update(id: String, version: String) => core::ignore_server_update(id, version).await;
    check_server_update(id: String) => core::check_server_update(id).await;
    latest_dray(beta: bool) => Said(core::latest_dray(beta).await);
    forward_port(server: String, port: u16) => core::forward_port(server, port).await;
    carry_bot(from: String, to: String, path: String) => core::carry_bot(from, to, path).await;
    resume_boat(id: String) => core::resume_boat(id).await;
    extend_boat(id: String, minutes: u32) => core::extend_boat(id, minutes).await;
    cloud_info() => Said(core::cloud_info().await);
    cloud_bot_size() => Said(core::cloud_bot_size().await);
    set_cloud_bot_size(size: Option<String>) => core::set_cloud_bot_size(size).await;
    start_cloud_machine(repo: Option<String>, org: Option<String>, size: Option<String>, kind: Option<String>, task: Option<String>) => core::start_cloud_machine(repo, org, size, kind, task).await;
    drop_cloud_machine(id: String) => core::drop_cloud_machine(id).await;
    save_cloud_transcript(server: String, session_id: String, snapshot: Value) => core::save_cloud_transcript(server, session_id, snapshot).await;
    cloud_transcript(server: String, session_id: String) => Said(core::cloud_transcript(server, session_id).await);
}

/// What an SSH add or survey fails with: its words, and what the reader can do.
pub type Failure = ssh::Failure;

#[cfg(test)]
mod tests {
    use super::*;

    /// The React app's own list of what `servers.rs` answers, read out of its
    /// `generate_handler!`.
    #[test]
    fn answers_every_command_the_connections_have() {
        let lib = include_str!("../../../../desktop/src-tauri/src/lib.rs");
        let handler = lib.split_once("generate_handler![").unwrap().1;
        let handler = handler.split_once("])").unwrap().0;
        let named = handler.lines().filter_map(|line| {
            let line = line.trim().trim_end_matches(',');
            line.strip_prefix("servers::")
        });
        // The webview's own plumbing, and what the wire answers itself.
        let plumbing = ["server_invoke", "server_cancel", "terminal_events", "upload_attachment"];
        let mut theirs: Vec<_> = named.filter(|n| !plumbing.contains(n)).collect();
        let mut ours = ANSWERED_HERE.to_vec();
        theirs.sort();
        ours.sort();
        assert_eq!(ours, theirs);
    }
}
