//! The socket an agent reaches Dray through.
//!
//! Every other command in this app travels frontend → Rust. This one travels
//! the other way: the `dray` CLI connects, asks for a session, and the frontend
//! learns about it from an event rather than from the return value of something
//! it called. That inversion is the whole of what this module adds — the work
//! itself goes through [`SessionManager::send_msg`], the same function the
//! composer reaches, so a session created here is not a second kind of session.
//!
//! Newline-delimited JSON over a unix socket at `~/.dray/dray.sock` — or
//! the same name in this build's own home, see [`socket_path`] — one
//! request per connection. Nothing on the network can reach it at all, and
//! access control is the containing directory's `0700` — see
//! [`serve`](serve) for why the socket's own mode cannot be the boundary.

use crate::{
    bots,
    events::{ApprovalPolicy, MessageSender},
    git::Base,
    issues::{self, IssueRef, IssueTracker},
    models::{default_model_for, id_for_arg, models_for, runs_on, Effort, ModelId},
    session::{manager, Harness},
    sink::Sink,
    drafts::{self, StoredDraft, DRAFTS_CHANGED},
    store::{self, SessionIndexItem},
};
use anyhow::{bail, Context, Result};
use dray_proto::{
    encode_line, AttachSession, CreateDraft, CreateSession, DraftSummary, Envelope, StartDraft, IssueInput, IssueLink, LinkIssues, ListSessions, PluginRequest, TrackerRequest, Request,
    Response, SendMessage, SendToBot, SessionSummary, SetAside, MAX_LINE, OLDEST_SPOKEN, PROTOCOL_VERSION,
};
use std::path::Path;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};

/// Emitted when a session is created by something other than the composer, so
/// the sidebar gains the row without a refetch.
///
/// Carries the index item alone, not a `SessionSnapshot`. The frontend's
/// `agent_event` listener writes into sessions it already holds and drops
/// events for ids it doesn't — so shipping a snapshot would open a window where
/// the transcript is half-built in memory and half only on disk. An index item
/// leaves the transcript unread until the row is clicked, and
/// `handleSelectSessionIndexItem` already loads it whole from disk at that
/// point.
pub const SESSION_CREATED: &str = "session_created";

/// A session's index entry changed from here — settled, unsettled, set aside —
/// carrying the entry as it now stands. The sidebar's own buttons need none:
/// the frontend made those writes and merges what they answered.
pub const SESSION_CHANGED: &str = "session_changed";

/// A session was deleted, from any client. Carries the id alone: the entry is
/// gone, and a client drops the row and whatever it held for it.
pub const SESSION_DELETED: &str = "session_deleted";

/// The payload of [`SESSION_DELETED`].
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SessionDeletedEvent {
    pub session_id: String,
}

/// `dray session model` moved a session's pick, carrying the entry as it now
/// stands. Apart from [`SESSION_CHANGED`] because a composer showing that
/// session has to take the new pick over its own, which no other change to
/// the entry may make it do.
pub const SESSION_MODEL_CHANGED: &str = "session_model_changed";

/// Emitted when `dray issue link` or `dray issue unlink` changes what a session
/// is tagged with, so the panel's Issue tab appears, redraws or goes away
/// without a reselect.
///
/// This socket is the one channel that reaches Rust without the frontend
/// asking, so a link made over it was invisible until the next send answered
/// with `SendOutcome.issues` — see #256. The *whole* list rides along rather
/// than a delta, which is the rule that answer already follows: re-tagging
/// replaces an entry rather than appending one.
pub const ISSUES_CHANGED: &str = "issues_changed";

/// The payload of [`ISSUES_CHANGED`].
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssuesChangedEvent {
    pub session_id: String,
    pub issues: Vec<IssueRef>,
}

/// A spawned session may spawn; its children may not. Walked off
/// `parent_session_id` rather than stored as a number, so there is no depth
/// field free to disagree with the chain it describes.
const MAX_DEPTH: usize = 2;

/// The socket this build listens on: `dray.sock`, in its own home.
///
/// Split by home because the release app is normally running while a dev build
/// is being worked on, and one path between them means whichever started last
/// owns the channel — `bind` unlinks the other's socket, so the app left behind
/// keeps a listener no `dray` will ever reach again. A dev build always has a
/// home of its own (`store::home_override`), which the CLI's own resolver
/// below knows nothing of.
///
/// Under `DRAY_HOME` the socket moves with the data, so a second process on
/// its own directory takes no channel from the app's.
pub fn socket_path() -> Option<std::path::PathBuf> {
    if let Some(home) = store::home_override() {
        return Some(home.join(dray_proto::SOCKET_NAME));
    }
    dray_proto::socket_path()
}

/// What a spawned agent's `DRAY_ENDPOINT` is set to.
///
/// Injected rather than left to the CLI's own default, so a session started by
/// the dev app reaches the dev app. Without it every `dray` call inside a dev
/// session would go to the release app's socket and create sessions in the
/// wrong sidebar.
pub fn child_endpoint() -> Option<String> {
    socket_path().map(|path| path.to_string_lossy().into_owned())
}

/// Binds the socket and serves it for the life of the process.
///
/// Errors are logged and swallowed by the caller: orchestration is a side
/// channel, and an app that refuses to start because a socket is in use would
/// be trading the whole product for a feature.
#[cfg(unix)]
pub async fn serve(app: Sink) -> Result<()> {
    let path = socket_path().context("could not resolve the socket path")?;

    // Creates `~/.dray` and narrows it to `0700`, which is what actually
    // guards this socket. `bind` applies the process umask, so under a
    // permissive one the socket lands world-writable and stays that way until
    // `restrict` runs a moment later — a window another local account can
    // connect through and reach session creation unauthenticated. Measured:
    // umask 022 gives 0755, umask 000 gives 0777.
    //
    // A directory cannot have that window. Connecting needs search permission
    // on every directory in the path, so `0700` there settles it before the
    // socket exists at all. The chmod below stays as a second line rather than
    // the only one.
    let dir = store::get_home_app_dir().await?;
    check_private(&dir).await?;

    accept_callers(Socket::bind(&path)?, &path, app).await;
    Ok(())
}

/// Answers every caller of `socket`, and never returns.
#[cfg(unix)]
async fn accept_callers(mut socket: Socket, path: &Path, app: Sink) {
    let mut check = tokio::time::interval(SOCKET_CHECK);
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            accepted = socket.listener.accept() => {
                let stream = match accepted {
                    Ok((stream, _)) => stream,
                    Err(e) => {
                        crate::serve::accept_failed("orchestration", &e).await;
                        continue;
                    }
                };

                let app = app.clone();
                // Per connection, so one slow create cannot hold the next caller off.
                tokio::spawn(async move {
                    if let Err(e) = handle(stream, &app).await {
                        eprintln!("[orchestration conn err] {e:#}");
                    }
                });
            }
            _ = check.tick() => {
                socket.heal(path).await;
            }
        }
    }
}

/// Windows serves a named pipe in the socket's place, named after the socket
/// path (`dray_proto::pipe_name`), so each home still keeps its own channel.
/// A pipe is no file: nothing can unlink or replace it, so there is nothing to
/// heal. `first_pipe_instance` refuses a name another live process already
/// serves, which is the "a Dray already lives here" answer the unix bind gets
/// from its connect check.
#[cfg(windows)]
pub async fn serve(app: Sink) -> Result<()> {
    use tokio::net::windows::named_pipe::ServerOptions;

    let path = socket_path().context("could not resolve the socket path")?;
    store::get_home_app_dir().await?;
    let name = dray_proto::pipe_name(&path.to_string_lossy());
    let owner = crate::platform::OwnerOnly::new().context("could not make the pipe's security descriptor")?;
    let create = |first: bool| {
        let mut attributes = owner.attributes();
        // SAFETY: the attributes point at `owner`'s descriptor, which outlives
        // every instance made here.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .create_with_security_attributes_raw(&name, (&raw mut attributes).cast())
        }
        .with_context(|| format!("could not create {name} for {}", path.display()))
    };

    let mut server = create(true)?;
    loop {
        // A caller that opens and drops the pipe before this sees it (the
        // server's own startup probe does) leaves the instance broken, and
        // `connect` on it fails at once forever after. A fresh one, after a
        // pause so a failure that does repeat cannot spin a core.
        if let Err(e) = server.connect().await {
            eprintln!("[orchestration accept err] {e}");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            server = next_instance(&create).await;
            continue;
        }
        let connected = server;
        // The next instance before this one is served, or a caller arriving
        // meanwhile finds no pipe and reads Dray as closed.
        server = next_instance(&create).await;
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(e) = handle(connected, &app).await {
                eprintln!("[orchestration conn err] {e:#}");
            }
        });
    }
}

/// A pipe instance, retried until one is made: a failed create ends nothing,
/// as a failed accept ends nothing on Unix. Logged once per failing run.
#[cfg(windows)]
async fn next_instance(
    create: &impl Fn(bool) -> Result<tokio::net::windows::named_pipe::NamedPipeServer>,
) -> tokio::net::windows::named_pipe::NamedPipeServer {
    let mut logged = false;
    loop {
        match create(false) {
            Ok(server) => return server,
            Err(e) if !logged => {
                eprintln!("[orchestration] {e:#}; retrying");
                logged = true;
            }
            Err(_) => {}
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

/// How often the socket path is checked against the file this process bound.
/// One `stat` a tick; a longer gap is that much longer of every `dray` call
/// failing.
#[cfg(unix)]
const SOCKET_CHECK: std::time::Duration = std::time::Duration::from_secs(5);

/// `(dev, ino)`: what tells the socket this process bound apart from another
/// file later put at the same path.
#[cfg(unix)]
type FileId = (u64, u64);

#[cfg(unix)]
fn file_id(path: &Path) -> std::io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;

    let meta = std::fs::symlink_metadata(path)?;
    Ok((meta.dev(), meta.ino()))
}

/// What the socket path names on one check.
#[cfg(unix)]
#[derive(Debug, PartialEq, Eq)]
enum PathState {
    Ours,
    Gone,
    Other(FileId),
}

#[cfg(unix)]
fn path_state(bound: FileId, seen: std::io::Result<FileId>) -> PathState {
    match seen {
        Ok(id) if id == bound => PathState::Ours,
        Ok(id) => PathState::Other(id),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => PathState::Gone,
        // Unreadable says nothing about whose socket it is, so it is left be.
        Err(_) => PathState::Ours,
    }
}

/// The listener, and what is known about the path it was bound at.
///
/// A listening socket is tied to its inode, not its name. Unlink the file or
/// put another in its place and this listener keeps accepting on an inode no
/// path reaches, while every `dray` call meets nothing or a dead file and reads
/// it as Dray not running. Deleting `~/.dray` does it; so did a sandbox
/// restored from a snapshot, whose disk was swapped under a running server and
/// left a copied socket file behind (#801). [`Socket::heal`] binds again.
#[cfg(unix)]
struct Socket {
    listener: UnixListener,
    id: FileId,
    /// A live socket found holding the path, left to its owner. Probing it
    /// every tick would hand that process an empty connection each time.
    yielded: Option<FileId>,
    /// Whether the last rebind failed, so a lasting failure logs once.
    failing: bool,
}

#[cfg(unix)]
impl Socket {
    /// Binds the path, unlinking whatever stale file holds it, and narrows the
    /// socket to `0600`.
    ///
    /// A socket file outlives the process that made it — a crash or a SIGKILL
    /// leaves one behind, and binding onto it fails with "address in use". The
    /// file is not a lock and holds nothing, so removing it is safe *because
    /// this path names one build*: unlinking can only ever take the channel
    /// from another copy of the same build, never from the release app a dev
    /// one is running beside.
    fn bind(path: &Path) -> Result<Self> {
        std::fs::remove_file(path).ok();

        let listener = UnixListener::bind(path)
            .with_context(|| format!("could not bind {}", path.display()))?;

        restrict(path)?;

        Ok(Self {
            listener,
            id: file_id(path).context("could not read the socket just bound")?,
            yielded: None,
            failing: false,
        })
    }

    /// Binds again when the path no longer names this socket and nothing live
    /// answers there. Returns whether it did.
    ///
    /// The connect is what keeps two processes from taking the path back and
    /// forth: one that answers owns it, so this one leaves it be. Only a path
    /// that is gone or refuses is ours to take.
    async fn heal(&mut self, path: &Path) -> bool {
        let seen = match path_state(self.id, file_id(path)) {
            PathState::Ours => return false,
            PathState::Gone => None,
            PathState::Other(id) => Some(id),
        };

        if seen.is_some() && seen == self.yielded {
            return false;
        }

        match UnixStream::connect(path).await {
            Ok(_) => {
                if let Some(id) = seen {
                    self.yielded = Some(id);
                    eprintln!(
                        "[orchestration] socket at {} belongs to another live process; leaving it",
                        path.display()
                    );
                }
                return false;
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) => {}
            Err(_) => return false,
        }

        match rebind(path).await {
            Ok(socket) => {
                *self = socket;
                eprintln!("[orchestration] socket at {} was replaced; rebound", path.display());
                true
            }
            Err(e) => {
                if !self.failing {
                    eprintln!(
                        "[orchestration] socket at {} was replaced; could not rebind: {e:#}",
                        path.display()
                    );
                }
                self.failing = true;
                false
            }
        }
    }
}

/// Recreates the socket's directory if it went, narrows it to `0700` the way
/// startup does, checks it, then binds.
///
/// Not through `store::get_home_app_dir`, which answers from a cache and would
/// never notice the directory was deleted. The narrowing is not redundant with
/// creating at `0700`: a session's log write can recreate the directory first,
/// under the umask, and a check alone would then refuse it forever.
#[cfg(unix)]
async fn rebind(path: &Path) -> Result<Socket> {
    let dir = path.parent().context("the socket path has no directory")?;
    tokio::fs::create_dir_all(dir)
        .await
        .with_context(|| format!("could not create {}", dir.display()))?;
    store::restrict_to_owner(dir).await;

    check_private(dir).await?;
    Socket::bind(path)
}

/// Refuses a directory any other account can reach.
///
/// `get_home_app_dir`'s narrowing is best-effort — the app has to start
/// whether or not it lands — so this checks rather than assumes. A directory
/// that stayed group- or world-reachable leaves the racy chmod as the socket's
/// only guard, and binding anyway would be serving session creation to every
/// account on the machine.
///
/// Refusing costs orchestration and nothing else, which is the bargain this
/// whole module already makes: the caller logs and drops the error, and the
/// app carries on without a side channel.
#[cfg(unix)]
async fn check_private(dir: &Path) -> Result<()> {
    let mode = owner_bits(dir).await?;
    if mode & 0o077 != 0 {
        bail!(
            "{} is mode {mode:04o}; refusing to serve a socket that other accounts can reach. \
             Run `chmod 700 {}` and restart.",
            dir.display(),
            dir.display()
        );
    }
    Ok(())
}

/// The permission bits on a directory, for the check above.
#[cfg(unix)]
async fn owner_bits(path: &Path) -> Result<u32> {
    use std::os::unix::fs::PermissionsExt;

    let meta = tokio::fs::metadata(path)
        .await
        .with_context(|| format!("could not read {}", path.display()))?;

    Ok(meta.permissions().mode() & 0o777)
}

/// `0600` on the socket itself. Defence in depth behind the `0700` directory,
/// which is the boundary that holds from before the socket exists — this one
/// cannot, because `bind` has already applied the umask by the time it runs.
#[cfg(unix)]
fn restrict(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .context("could not restrict the socket")
}

/// Which side is behind decides the cure, so the line names one command rather
/// than leaving the reader — usually an agent, reading this as tool output — to
/// work out which half to touch.
fn mismatch(theirs: u32) -> String {
    let cure = if theirs < PROTOCOL_VERSION {
        "run `dray update`"
    } else {
        "update the Dray app"
    };

    format!("this dray CLI speaks protocol v{theirs}, the app speaks v{PROTOCOL_VERSION} — {cure}")
}

/// Answered before the request is even looked at: a CLI older than
/// [`OLDEST_SPOKEN`] must be told to upgrade, not handed a guess at what it
/// meant — and one newer than this app must be told the same, which is why `v`
/// is read on its own first. `Envelope` flattens the request in, so a variant
/// this build cannot spell fails the whole parse and the version would never
/// be seen. Anything in between is answered: the CLI stamps each request with
/// the oldest version that carries it, so an in-range line means what it says.
fn refusal(line: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Version {
        v: u32,
    }
    let Version { v } = serde_json::from_str(line).ok()?;
    (!(OLDEST_SPOKEN..=PROTOCOL_VERSION).contains(&v)).then(|| mismatch(v))
}

/// A secret ask from a CLI before v49, which would tell the agent to `cat`
/// a path: the answer is a grant now, which that CLI cannot print.
fn pre_vault(envelope: &Envelope) -> bool {
    matches!(envelope.request, Request::RequestSecret(_)) && envelope.v < 49
}

/// Reads one request, answers it, closes. A connection carries one command so
/// that a client crashing mid-line costs nothing but itself.
async fn handle<S: AsyncRead + AsyncWrite>(stream: S, app: &Sink) -> Result<()> {
    let (read_half, mut write_half) = tokio::io::split(stream);

    let mut line = String::new();
    BufReader::new(read_half.take(MAX_LINE))
        .read_line(&mut line)
        .await
        .context("could not read the request")?;
    // An agent on a warm spare names the spare's placeholder as its session.
    let line = crate::harness::warm::unalias(&line);

    let response = match refusal(&line) {
        Some(error) => Response::error(error),
        None => match serde_json::from_str::<Envelope>(&line) {
            Ok(envelope) if pre_vault(&envelope) => Response::error(
                "this dray is older than this server's vault: secrets are no longer files. Run `dray update`, then ask again.",
            ),
            Ok(envelope) => match route(envelope.request, app).await {
            Ok(response) => response,
            // Reported rather than logged: the caller is an agent, and this
            // string is what it reads back as tool output.
                Err(e) => Response::error(format!("{e:#}")),
            },
            Err(e) => Response::error(format!("could not parse the request: {e}")),
        },
    };

    write_half
        .write_all(encode_line(&response)?.as_bytes())
        .await
        .context("could not write the response")?;

    Ok(())
}

/// What the socket answers: a request for another machine goes there, and one
/// naming a session this index has never heard of goes to whichever connected
/// machine holds it — asked only on that miss, so an ordinary call costs no
/// round trip. A forwarded request never comes through here, so it cannot
/// bounce on to a third machine.
async fn route(request: Request, app: &Sink) -> Result<Response> {
    let parent = started_under(&request).map(str::to_string);
    let response = route_to(request, app).await?;
    if let (Some(parent), Response::Created { session, .. }) = (parent, &response) {
        announce_task(&parent, session, app).await;
    }
    Ok(response)
}

/// The session a request starting a new one names as its parent.
fn started_under(request: &Request) -> Option<&str> {
    match request {
        Request::CreateSession(r) => r.parent_session_id.as_deref(),
        Request::StartDraft(r) => r.parent_session_id.as_deref(),
        Request::OnMachine(on) => started_under(&on.request),
        _ => None,
    }
}

/// Logs a task's start in the bot chat that started it, wherever the task
/// runs, so the chat's "Started a new task" row never depends on reading the
/// bot's shell call — a `| tail -1` or a script hides the id it prints. Only
/// here, where the parent is: a far machine creating it holds no such chat.
async fn announce_task(parent: &str, task: &SessionSummary, app: &Sink) {
    let Ok(Some(chat)) = store::get_session_index_item(parent).await else { return };
    if bots::bot_at(&chat.cwd).await.is_none() {
        return;
    }
    let payload = crate::events::AgentEventPayload::TaskStarted {
        task_id: task.session_id.clone(),
        title: task.title.clone(),
    };
    // Logged, not posted: starting a task is not the bot saying anything.
    if let Err(e) = manager().log_event(&chat.session_id, chat.harness, payload, app).await {
        eprintln!("[orchestration] could not log task {} in {}: {e:#}", task.session_id, chat.session_id);
    }
}

async fn route_to(request: Request, app: &Sink) -> Result<Response> {
    if let Request::OnMachine(on) = request {
        // `here` is this machine, past the project's default.
        if on.machine == crate::projects::RUNS_HERE {
            return route_here(*on.request, app).await;
        }
        return on_machine(&on.machine, *on.request, app).await;
    }
    #[cfg(any(feature = "serve", feature = "desktop"))]
    if let Some(machine) = bot_default_machine(&request).await {
        return on_machine(&machine, request, app).await;
    }
    route_here(request, app).await
}

/// Where a bot's new task goes when it names no machine: its project's
/// default (#1861). Only a bot's: the composer, the phone and a reader's own
/// `dray` keep starting where they are.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn bot_default_machine(request: &Request) -> Option<String> {
    let Request::CreateSession(create) = request else { return None };
    let parent = store::get_session_index_item(create.parent_session_id.as_deref()?).await.ok()??;
    if !bots::in_bot_tree(&parent).await {
        return None;
    }
    let path = create.project_path.clone().unwrap_or_else(|| parent.project_path.clone());
    crate::projects::runs_on_for(&path).await
}

/// [`route_to`] once the machine is settled as this one.
async fn route_here(request: Request, app: &Sink) -> Result<Response> {
    // A bot here takes a task from any machine it reaches (`attach_from_afar`),
    // so the attach is this machine's to make.
    if let Request::AttachSession(attach) = &request {
        if bots::find_bot(&attach.bot).await.is_ok() {
            return dispatch(request, app).await;
        }
    }
    #[cfg(any(feature = "serve", feature = "desktop"))]
    if let Some(id) = session_named(&request) {
        if store::get_session_index_item(id).await?.is_none() {
            // Where this server already knows the machine — a bot's task
            // started there, or a flag held for it — asked straight, with a
            // call's whole budget as `--machine` gets: a sweep cannot find one
            // whose machine is down or slow, and set-aside holds it then (#1050).
            let known = match crate::held_flags::machine_of(id).await {
                Some(machine) => Some(machine),
                None => crate::remote_reports::machine_of(id).await,
            };
            if let Some(machine) = known {
                return match request {
                    Request::SetAside(aside) => elsewhere::set_aside(&machine, aside, app).await,
                    request => on_machine(&machine, request, app).await,
                };
            }
            match elsewhere::locate(id).await {
                elsewhere::Located::On(machine) => return on_machine(&machine, request, app).await,
                // Not asked is not absent, so "no session" says which went unasked.
                elsewhere::Located::Missing(unasked) if !unasked.is_empty() => {
                    let note = elsewhere::unasked_note(&unasked);
                    return dispatch(request, app).await.map_err(|e| anyhow::anyhow!("{e:#}{note}"));
                }
                elsewhere::Located::Missing(_) => {}
            }
        }
    }
    dispatch(request, app).await
}

/// The session a verb acts on, for [`route`] to look for elsewhere.
#[cfg(any(feature = "serve", feature = "desktop"))]
fn session_named(request: &Request) -> Option<&str> {
    match request {
        Request::SendMessage(r) => Some(&r.session_id),
        Request::LinkIssues(r) => Some(&r.session_id),
        Request::RenameSession(r) => Some(&r.session_id),
        Request::StopSession(r) => Some(&r.session_id),
        Request::SettleSession(r) => Some(&r.session_id),
        Request::DetachSession(r) => Some(&r.session_id),
        // A bot here takes it in `route_to`; one elsewhere is the task's machine's to find.
        Request::AttachSession(r) => Some(&r.session_id),
        Request::SetAside(r) => Some(&r.session_id),
        Request::Share(r) => Some(&r.session_id),
        Request::Browser(r) => Some(&r.session_id),
        Request::Terminal(r) => Some(&r.session_id),
        Request::MergeCard(r) => Some(&r.session_id),
        Request::IssueCard(r) => Some(&r.session_id),
        Request::RequestSecret(r) => Some(&r.session_id),
        Request::CancelSecret(r) => Some(&r.session_id),
        Request::SetNeed(r) => Some(&r.session_id),
        Request::AskQuestion(r) => Some(&r.session_id),
        Request::CloseQuestion(r) | Request::ListQuestions(r) => Some(&r.session_id),
        Request::ReadMessage(r) => Some(&r.session_id),
        Request::React(r) => Some(&r.session_id),
        Request::SetModel(r) => Some(&r.session_id),
        // Never `AddVideo` or `AddImage`: its path is this machine's, and forwarded it would
        // name a file the other machine does not have, or a different one.
        _ => None,
    }
}

/// Requests about the machine they run on — its server list, its listener —
/// which no other machine may make for it.
fn this_machine_only(request: &Request) -> bool {
    matches!(
        request,
        Request::OnMachine(_)
            | Request::AddServer(_)
            | Request::ListServers
            | Request::RemoveServer(_)
            | Request::RenameServer(_)
            | Request::SetServerOn(_)
            | Request::SetRemoteAccess(_)
            | Request::ShareMachines(_)
            | Request::Login
            | Request::LinkStatus
            | Request::Logout
            // A grant is this machine's, and another may not learn its secrets.
            | Request::SecretPath(_)
            | Request::GetSecret(_)
            | Request::ListSecrets
            | Request::GithubToken
            | Request::GithubRepoToken(_)
            // Reaches the org's other machines itself, through this one's links.
            | Request::BotMemory(_)
    )
}

/// [`reach`] as a [`job`]: its future carries a whole forward, and every
/// caller would otherwise hold a copy of it on the stack.
fn on_machine<'a>(machine: &'a str, request: Request, app: &'a Sink) -> Job<'a> {
    job(move || reach(machine, request, app))
}

#[cfg(any(feature = "serve", feature = "desktop"))]
async fn reach(machine: &str, mut request: Request, app: &Sink) -> Result<Response> {
    if this_machine_only(&request) {
        bail!("`dray machine` and `dray server` act on this machine alone — drop --machine");
    }
    if machine == "all" {
        let Request::ListSessions(list) = request else {
            bail!("only `dray session ls` takes --machine all");
        };
        return elsewhere::list_everywhere(list).await;
    }
    if let Request::SetAside(aside) = request {
        return elsewhere::set_aside(machine, aside, app).await;
    }
    // Read before the send, since a flush landing during it empties the file.
    let held_at_send = match &request {
        Request::SendMessage(send) => crate::held_flags::list().await.into_iter().find(|h| h.session_id == send.session_id),
        _ => None,
    };
    // A settle held behind a merge goes before the message, never after it:
    // landing later, it would stop the turn the message starts. Not put back
    // on a failed send, since a lost reply can hide a message that arrived;
    // a task left unsettled is the cheaper mistake.
    let held_at_send = match held_at_send {
        Some(held) if held.archived == Some(true) => {
            if crate::held_flags::unhold(&held.session_id).await?.is_some() {
                crate::held_flags::announce(app, Vec::new()).await;
            }
            None
        }
        other => other,
    };
    let creates = matches!(request, Request::CreateSession(_));
    // Taken off the create: the size is the machine's, and the machine's own
    // server would refuse a create naming one.
    let size = match &mut request {
        Request::CreateSession(create) => create.size.take(),
        _ => None,
    };
    // A plugin's id names a sandbox only once the plugins are read.
    crate::byo_boat::plugin::ensure_loaded().await;
    let on_boat = elsewhere::sandbox(machine);
    if size.is_some() && machine != elsewhere::CLOUD && on_boat.is_none() {
        bail!("{SIZE_NEEDS_MACHINE}");
    }
    let starts = creates || matches!(request, Request::StartDraft(_));
    // A bot made on Cloud gets a machine of its own, which it keeps: the
    // name is its machine's too.
    let bot_named = match &request {
        Request::CreateBot(bot) => Some(bot.name.clone()),
        _ => None,
    };
    if machine == elsewhere::CLOUD && !creates && bot_named.is_none() {
        bail!("only `dray session new` and `dray bot new` take --machine cloud — a cloud task's own machine is named on its row");
    }
    if let Some(p) = on_boat.filter(|_| !creates) {
        bail!("only `dray session new` takes --machine {} — a {} task's own machine is named on its row", p.id(), p.label());
    }
    // Cloud for tasks is paused (#1862): Cloud runs bots alone.
    if machine == elsewhere::CLOUD && bot_named.is_none() {
        bail!("Dray Cloud runs bots only for now, so a task can't start there — start it here, or on another machine with --machine <name>");
    }
    let asks_bot = match &request {
        Request::SendToBot(send) if send.ask => Some(send.bot.clone()),
        _ => None,
    };
    let settles = match &request {
        Request::SettleSession(settle) if settle.settled => Some(settle.clone()),
        _ => None,
    };
    let wakes = match &request {
        Request::SettleSession(settle) if !settle.settled => Some(settle.session_id.clone()),
        Request::SendMessage(send) => Some(send.session_id.clone()),
        _ => None,
    };
    let carries = match &request {
        Request::CreateSession(create) => create.harness.clone(),
        Request::CreateBot(create) => create.harness.clone(),
        _ => None,
    };
    // On a sandbox `--project` may name the GitHub repo itself: the machine
    // clones it, so no checkout here is needed to read a remote from. A folder
    // here by that name is still a folder.
    let named_repo = match &mut request {
        Request::CreateSession(create) if machine == elsewhere::CLOUD || on_boat.is_some() => {
            let named = create
                .project_path
                .as_deref()
                .filter(|p| !Path::new(&expand_home(p)).is_dir())
                .and_then(crate::git::github_repo_named);
            // A session `--base` is resolved in its own checkout, which must
            // be of the repo named, or the task would fork another repo's work.
            if let (Some(repo), Some(base)) = (&named, &create.base) {
                if let Some(session) = store::get_session_index_item(base).await? {
                    if crate::git::origin(&session.project_path).await.as_deref() != Some(repo.as_str()) {
                        bail!("session {base} is not in {repo}, so it can't be the base of a task there");
                    }
                    create.project_path = Some(session.project_path);
                }
            }
            named
        }
        _ => None,
    };
    let mut forward = elsewhere::prepare(request).await?;
    if named_repo.is_some() {
        forward.origin = named_repo;
    }
    // Named, so the answer the bot's server keeps for it is collected here
    // (#1463). With no sender the far side refuses it, as a local ask is.
    if asks_bot.is_some() && forward.sender.is_some() {
        forward.ask = Some(crate::remote_asks::mint());
    }
    let placed = match (machine == elsewhere::CLOUD, &bot_named) {
        (true, Some(name)) => Some(elsewhere::start_cloud_bot(name).await?),
        (true, None) => Some(elsewhere::start_cloud(forward.origin.as_deref(), size.as_deref()).await?),
        (false, _) => match on_boat {
            Some(p) => Some(elsewhere::start_boat(p, forward.origin.as_deref(), size.as_deref()).await?),
            None => None,
        },
    };
    let machine = placed.as_deref().unwrap_or(machine);
    let carried = match &carries {
        Some(harness) => elsewhere::carry_agent(machine, harness).await,
        None => Ok(()),
    };
    let response = match (&settles, carried) {
        (_, Err(e)) => Err(e),
        (Some(settle), _) => elsewhere::forward_settle(machine, &forward, settle).await,
        (None, _) => elsewhere::forward(machine, &forward).await,
    };
    // Its machine is the task's alone, so one that never got the task goes.
    // A lost reply proves nothing, so the machine is asked before it goes.
    // Never the bots' machine, which every cloud bot shares.
    if let Some(id) = placed.as_ref().filter(|_| bot_named.is_none()) {
        let unused = match &response {
            Ok(Response::Created { .. }) => false,
            Ok(Response::Bot { .. }) if bot_named.is_some() => false,
            Ok(_) => true,
            Err(_) => elsewhere::holds_nothing(id).await,
        };
        if unused {
            if on_boat.is_some() {
                let _ = crate::byo_boat::boat_drop(id.clone()).await;
            } else {
                elsewhere::drop_cloud(id).await;
            }
        }
    }
    let response = response?;
    // A refusal answers as `Response::Error`, so a row means it landed.
    if let (Some(settle), Response::Session { .. }) = (&settles, &response) {
        crate::stalls::remote_settled(&settle.session_id).await;
    }
    // A settled task tracked here is asked after slowly; unsettled from here,
    // its next report is collected at the usual pace.
    if let Some(id) = &wakes {
        crate::remote_reports::unpause(id).await;
    }
    // Ours to count: the hello told that machine to leave it to us, where
    // this build reports. Spawned, since the row is one more call there.
    if let (true, Response::Created { session, .. }) = (starts, &response) {
        // A keyless server leaves it to that machine, whose hello said so,
        // or both would count it once the app collected them.
        if !crate::analytics::client_counts() && crate::analytics::reports() {
            let by_bot = forward.caller.as_ref().is_some_and(|c| c.bot_tree);
            crate::spawn(elsewhere::count_started(machine.to_string(), session.session_id.clone(), by_bot));
        }
    }
    // The task's server keeps its reports, and this server holds the link to
    // collect them by; the other way round usually does not exist.
    if let (true, Some(caller), Response::Created { session, .. }) = (starts, &forward.caller, &response) {
        if caller.bot_tree {
            let saved = crate::machines::on(machine).await.map_err(anyhow::Error::msg)?;
            crate::remote_reports::track(&saved.id, &session.session_id, &caller.session.session_id).await?;
        }
    }
    if let (Some(bot), Some(id), Some(from), Response::BotSent { .. }) =
        (asks_bot, forward.ask.clone(), &forward.sender, &response)
    {
        let saved = crate::machines::on(machine).await.map_err(anyhow::Error::msg)?;
        crate::remote_asks::track(id, &saved, &bot, from).await?;
        // A routine's run waits on the answer, as for a bot on this machine.
        if from.routine == Some(true) {
            crate::routines::asked(&from.session_id);
        }
    }
    // A message brings a set-aside session back, so a flag held from before
    // it must not stay put away. Dropped behind any flush writing it, and
    // undone there where that flush may have landed after the message.
    if let (Some(held), Response::Sent { .. }) = (held_at_send, &response) {
        let released = crate::held_flags::release(&held.session_id, &held.at).await?;
        if released == crate::held_flags::Released::Held {
            crate::held_flags::announce(app, Vec::new()).await;
        }
        // Only a flag the flush wrote: a newer choice, held or written
        // directly, is the reader's and stands.
        if held.aside == Some(true) && released == crate::held_flags::Released::Landed {
            let back = elsewhere::prepare(Request::SetAside(SetAside { session_id: held.session_id, aside: false })).await?;
            if let Err(e) = elsewhere::forward(machine, &back).await {
                eprintln!("[held flags] could not bring back after a send: {e:#}");
            }
        }
    }
    Ok(response)
}

/// A build with no serve wire has no client half to reach one with.
#[cfg(not(any(feature = "serve", feature = "desktop")))]
async fn reach(_machine: &str, _request: Request, _app: &Sink) -> Result<Response> {
    bail!("this build reaches no other machines")
}

/// What a machine forwarding a request knows and the one it lands on cannot
/// look up: the calling session, the sender, and which repository a path
/// there names. The serve command `orchestrate` takes it as its arguments.
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Forward {
    /// The envelope, judged by version on the far side as the socket would.
    pub line: String,
    /// The project's `origin`, so the far side finds its own checkout.
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub caller: Option<Caller>,
    #[serde(default)]
    pub sender: Option<MessageSender>,
    /// A `bot send --ask`'s question id, which the forwarding server collects
    /// the bot's answer by (#1463).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<String>,
}

/// The calling session's row, carried whole with its depth, since the
/// machine making its child has no index entry to walk.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Caller {
    pub session: SessionIndexItem,
    pub depth: usize,
    /// The caller is a bot's chat or under one, so the child's reports are
    /// kept for the forwarding server to collect (#958). Absent from an
    /// older one, whose tasks report nowhere.
    #[serde(default)]
    pub bot_tree: bool,
}

/// The serve command `orchestrate`: a request a Mac forwarded, answered as the
/// socket answers one, with what the Mac carried standing in for the lookups
/// this index cannot make.
pub async fn answer_forward(forward: Forward, app: Sink) -> Response {
    let answered = async {
        if let Some(error) = refusal(&forward.line) {
            bail!(error);
        }
        let envelope: Envelope = serde_json::from_str(&forward.line).context("could not parse the request")?;
        let mut request = envelope.request;
        if this_machine_only(&request) {
            bail!("that acts on the machine it runs on, so run it there");
        }
        localize(&mut request, forward.origin.as_deref()).await?;
        // A session `--base` from the Mac arrives as its branch, which this
        // checkout may hold only as the copy pushed to `origin`. Pinned to its
        // commit so it forks: taken by name, the new task would commit onto the
        // author's work. A branch the caller named is left for `resolve_base`'s
        // rules, as is a session id this index holds.
        match &mut request {
            Request::CreateSession(CreateSession {
                base: Some(base), project_path: Some(project), base_as_branch: false, ..
            })
            | Request::CreateDraft(CreateDraft {
                base: Some(base), project_path: Some(project), base_as_branch: false, ..
            }) if store::get_session_index_item(base).await?.is_none() => {
                let pushed = crate::git::pushed_branch(project, base).await?;
                *base = crate::git::resolve_commit(project, &pushed).await.unwrap_or(pushed);
            }
            // A named tag or commit this checkout has yet to fetch; a branch is
            // fetched by its own rules once it starts.
            Request::CreateSession(CreateSession {
                base: Some(base), project_path: Some(project), base_as_branch: true, ..
            })
            | Request::CreateDraft(CreateDraft {
                base: Some(base), project_path: Some(project), base_as_branch: true, ..
            }) if store::get_session_index_item(base).await?.is_none()
                && !crate::git::is_branch(project, base).await =>
            {
                *base = crate::git::pushed_branch(project, base).await?;
            }
            _ => {}
        }
        let caller = forward.caller.as_ref();
        let app = &app;
        // Each a `job`, as `dispatch`'s arms are: this sits under a bot's task
        // started on this machine from another.
        let answer = match request {
            Request::CreateSession(create) => job(move || create_session(create, caller, app)),
            Request::CreateDraft(create) => job(move || create_draft(create, caller, app)),
            Request::StartDraft(start) => job(move || start_draft(start, caller, app)),
            Request::CreateBot(create) => job(move || create_bot(create, caller, app)),
            Request::SendMessage(send) => job(move || send_message(send, forward.sender, app)),
            Request::SendToBot(send) => job(move || send_to_bot(send, forward.sender, forward.ask, app)),
            // A bot's machine handing it a task that runs here (`attach_from_afar`).
            Request::AttachSession(attach) if caller.is_some_and(|c| c.bot_tree) => job(move || async move {
                let chat = &caller.expect("matched above").session;
                attach_for_bot_elsewhere(&attach.session_id, &attach.bot, chat, app).await
            }),
            other => dispatch(other, app),
        };
        answer.await
    };
    answered.await.unwrap_or_else(|e| Response::error(format!("{e:#}")))
}

/// Points a project path from the forwarding Mac at this machine's checkout of
/// the same repository, matched on `origin`. Failing that, a path this machine
/// has is taken as named, which is how `--project` names one here.
async fn localize(request: &mut Request, origin: Option<&str>) -> Result<()> {
    let slot = match request {
        Request::CreateSession(create) => &mut create.project_path,
        Request::CreateDraft(create) => &mut create.project_path,
        // `--all` names no project, whatever path rode along.
        Request::ListSessions(list) | Request::ListDrafts(list) | Request::ListShares(list) if list.all => {
            return Ok(());
        }
        Request::ListSessions(list) | Request::ListDrafts(list) | Request::ListShares(list) => &mut list.project_path,
        _ => return Ok(()),
    };
    let Some(path) = slot.as_deref().map(expand_home) else { return Ok(()) };
    *slot = Some(path.clone());
    let projects = crate::projects::read_projects().await.map_err(anyhow::Error::from)?;
    if let Some(origin) = origin {
        for project in &projects {
            if crate::git::origin(&project.path).await.as_deref() == Some(origin) {
                *slot = Some(project.path.clone());
                return Ok(());
            }
        }
    }
    if Path::new(&path).is_dir() {
        return Ok(());
    }
    let attached: Vec<_> = projects.iter().map(|p| p.path.as_str()).collect();
    bail!(
        "this machine has no checkout of {} — attach one in Dray, or pass --project with a path here. Its projects: {}",
        origin.unwrap_or(&path),
        if attached.is_empty() { "none".to_string() } else { attached.join(", ") }
    )
}

/// Reaching other machines, through this server's own links to them
/// ([`crate::machines`]) — never the app's, so it works with the window closed
/// and on a server that has no app at all.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub(crate) mod elsewhere {
    use super::*;
    use crate::machines;
    use anyhow::anyhow;
    use futures_util::StreamExt;
    use serde_json::json;

    /// `--machine cloud`: a fresh Dray Cloud machine for one task, as the
    /// composer's Cloud pick starts one.
    pub const CLOUD: &str = "cloud";

    /// Starts a cloud machine and clones the project there, answering the
    /// machine's id. The app starts it, since it holds Dray Cloud's key and
    /// connections and writes the machine into `servers.json` once connected.
    pub async fn start_cloud(origin: Option<&str>, size: Option<&str>) -> Result<String> {
        let slug = origin
            .and_then(|o| o.strip_prefix("github.com/"))
            .filter(|slug| slug.split('/').count() == 2)
            .ok_or_else(|| anyhow!("Cloud runs projects on GitHub — pass --project owner/repo, or a checkout with a GitHub remote"))?;
        let id = match crate::serve::host_call("start_cloud_machine", json!({ "repo": slug, "size": size })).await {
            Some(Ok(id)) => id.as_str().unwrap_or_default().to_string(),
            Some(Err(e)) => bail!("couldn't start a cloud machine: {}", e.as_str().unwrap_or(&e.to_string())),
            None => bail!("Dray Cloud starts machines through the Dray app — open it and try again"),
        };
        let cloned = async {
            let saved = machines::on(&id).await?;
            machines::call(&saved, "clone_github_repo", json!({ "slug": slug })).await
        };
        if let Err(e) = cloned.await {
            drop_cloud(&id).await;
            bail!("couldn't clone {slug} onto its cloud machine: {e}");
        }
        Ok(id)
    }

    /// `--machine boat`, `instabox`, `agent37` or `e2b`: the reader's own
    /// account on that sandbox provider (#1861), or one account by its id
    /// (`boat-1a2b3c4d`) where they have several.
    pub fn sandbox(machine: &str) -> Option<crate::byo_boat::sandbox::Account> {
        crate::byo_boat::sandbox::Account::parse(machine)
    }

    /// A fresh sandbox on `p` for one task, made by this server with the key
    /// it holds — no app needed — from the project's base, the project cloned there.
    pub async fn start_boat(p: crate::byo_boat::sandbox::Account, origin: Option<&str>, size: Option<&str>) -> Result<String> {
        let label = p.label();
        let slug = origin
            .and_then(|o| o.strip_prefix("github.com/"))
            .filter(|slug| slug.split('/').count() == 2)
            .ok_or_else(|| anyhow!("{label} runs projects on GitHub — pass --project owner/repo, or a checkout with a GitHub remote"))?;
        let p = crate::byo_boat::held_account(p).await;
        let id = Box::pin(crate::byo_boat::start_sized_machine(slug.to_string(), p, size))
            .await
            .map_err(|e| anyhow!("couldn't start a machine on {label}: {e}"))?;
        let cloned = async {
            let saved = machines::on(&id).await?;
            machines::call(&saved, "clone_github_repo", json!({ "slug": slug })).await
        };
        if let Err(e) = cloned.await {
            let _ = crate::byo_boat::boat_drop(id).await;
            bail!("couldn't clone {slug} onto its {label} machine: {e}");
        }
        Ok(id)
    }

    /// A machine of its own for a bot named `name`, made on Cloud by the app
    /// as a task's is, at the size Settings keeps for bots.
    pub async fn start_cloud_bot(name: &str) -> Result<String> {
        match crate::serve::host_call("start_cloud_machine", json!({ "kind": "bot", "task": name })).await {
            Some(Ok(id)) => Ok(id.as_str().unwrap_or_default().to_string()),
            Some(Err(e)) => bail!("couldn't start a cloud machine: {}", e.as_str().unwrap_or(&e.to_string())),
            None => bail!("Dray Cloud starts machines through the Dray app — open it and try again"),
        }
    }

    /// Adds the agent `--harness` names onto `machine` where it is one added
    /// here and missing there: a task placed on a fresh sandbox, or sent to a
    /// server that never added it, runs the same agent under the same id.
    pub async fn carry_agent(machine: &str, harness: &str) -> Result<()> {
        let id = harness.strip_prefix(crate::harness::ACP_PREFIX).unwrap_or(harness);
        let Some(agent) = crate::harness::acp_agent::list().await.into_iter().find(|a| a.id == id) else {
            return Ok(());
        };
        let saved = machines::on(machine).await.map_err(anyhow::Error::msg)?;
        let there = machines::call(&saved, "acp_agents", json!({})).await.map_err(|e| {
            anyhow!("{machine} can't run agents added over ACP yet — update its Dray ({e})")
        })?;
        let held = there.as_array().and_then(|list| list.iter().find(|a| a["id"] == id)).cloned();
        let same = held
            .and_then(|a| serde_json::from_value::<crate::harness::acp_agent::AcpAgent>(a).ok())
            .map(|have| crate::harness::acp_agent::same_agent(&have, &agent));
        match same {
            Some(true) => {}
            Some(false) => bail!("{id} names another agent on {machine}; remove it there, or add this one under another name"),
            None => {
                machines::call(&saved, "acp_agent_adopt", json!({ "agent": agent }))
                    .await
                    .map_err(|e| anyhow!("couldn't add {} on {machine}: {e}", agent.label))?;
            }
        }
        Ok(())
    }

    /// Reports session `id`, which a forward just started on `machine`, with
    /// that machine's OS and sandbox. A row it cannot give goes uncounted.
    pub async fn count_started(machine: String, id: String, by_bot: bool) {
        let Ok(saved) = machines::on(&machine).await else { return };
        let Ok((row, met)) = machines::call_met(&saved, "session_index_item", json!({ "sessionId": id })).await else {
            return;
        };
        let Ok(item) = serde_json::from_value::<SessionIndexItem>(row) else { return };
        let remote = crate::analytics::Remote { os: met.os.as_deref(), sandbox: saved.sandbox() };
        crate::analytics::remote_session_started(&item, remote, false, by_bot, None);
    }

    /// Whether machine `id` answers with no sessions at all. One that does not
    /// answer may hold a task, so it counts as holding one.
    pub async fn holds_nothing(id: &str) -> bool {
        let Ok(saved) = machines::on(id).await else { return false };
        let rows = machines::call(&saved, "list_session_index_items", json!({ "archived": false })).await;
        matches!(rows, Ok(serde_json::Value::Array(rows)) if rows.is_empty())
    }

    /// Deletes cloud machine `id`, best effort: a machine left behind still
    /// goes when the app settles what runs on it, or by hand in Settings.
    pub async fn drop_cloud(id: &str) {
        let _ = crate::serve::host_call("drop_cloud_machine", json!({ "id": id })).await;
    }

    /// Where a sweep for one session id landed.
    #[derive(Debug, PartialEq)]
    pub enum Located {
        /// The id of the machine holding it.
        On(String),
        /// On no machine that answered. Each that did not, by name, with why.
        Missing(Vec<(String, String)>),
    }

    /// The machine holding session `id`, where one does: every machine is
    /// asked at once ([`machines::sweep`]) and the first that has it answers,
    /// so one asleep holds up only an id nobody has.
    pub async fn locate(id: &str) -> Located {
        let mut asked = machines::sweep("session_index_item", json!({ "sessionId": id })).await;
        let mut answers = Vec::new();
        while let Some((at, machine, row)) = asked.next().await {
            if matches!(&row, Ok(row) if !row.is_null()) {
                return Located::On(machine.id);
            }
            answers.push((at, machine, row));
        }
        // In the list's order, so the note names machines the same way each time.
        answers.sort_by_key(|(at, ..)| *at);
        located(answers.into_iter().map(|(_, m, row)| (m.id, m.name, row)).collect())
    }

    /// Sorts a sweep's answers: a row is the session, `null` a machine
    /// without it, and an error a machine that may still hold it.
    pub(crate) fn located(answers: Vec<(String, String, Result<serde_json::Value, String>)>) -> Located {
        let mut unasked = Vec::new();
        for (id, name, row) in answers {
            match row {
                Ok(row) if !row.is_null() => return Located::On(id),
                Ok(_) => {}
                Err(why) => unasked.push((name, why)),
            }
        }
        Located::Missing(unasked)
    }

    /// What "no session" adds for the machines a sweep could not ask.
    pub(crate) fn unasked_note(unasked: &[(String, String)]) -> String {
        let named: Vec<String> = unasked
            .iter()
            .map(|(name, why)| {
                let why = why.strip_prefix(&format!("{name}: ")).unwrap_or(why);
                format!("{name} ({why})")
            })
            .collect();
        format!(
            " here or on any machine that answered — {} could not be asked, so try again, or name its machine with --machine",
            named.join(", ")
        )
    }

    /// Session `id`'s row on the machine holding it, with that machine's id and
    /// name. Asked the way [`locate`] asks.
    pub async fn session_row(id: &str) -> Option<((String, String), SessionIndexItem)> {
        let mut asked = machines::sweep("session_index_item", json!({ "sessionId": id })).await;
        while let Some((_, machine, row)) = asked.next().await {
            if let Some(row) = row.ok().and_then(|row| serde_json::from_value(row).ok()) {
                return Some(((machine.id, machine.name), row));
            }
        }
        None
    }

    /// The branch checked out at `cwd` on machine `id`, or `None` where it
    /// does not answer or HEAD is detached.
    pub async fn branch_at(id: &str, cwd: &str) -> Option<String> {
        let saved = machines::on(id).await.ok()?;
        let status = tokio::time::timeout(machines::SWEEP, machines::call(&saved, "work_status", json!({ "cwd": cwd })))
            .await
            .ok()?
            .ok()?;
        status.get("branch")?.as_str().map(str::to_string)
    }

    /// What deleting `session_id`'s worktree on machine `id` would cost, or
    /// `None` where it does not say.
    pub async fn worktree_cost(id: &str, session_id: &str) -> Option<crate::git::WorktreeDisposition> {
        let saved = machines::on(id).await.ok()?;
        let cost = machines::call(&saved, "worktree_disposition", json!({ "sessionId": session_id }));
        serde_json::from_value(tokio::time::timeout(machines::SWEEP, cost).await.ok()?.ok()?).ok()
    }

    /// The open pull request on `branch` of `project` on machine `id`: number
    /// and URL, read through that machine's own `gh` and checkout.
    pub async fn open_pr(id: &str, project: &str, branch: &str) -> Result<Option<(u64, String)>> {
        let saved = machines::on(id).await.map_err(anyhow::Error::msg)?;
        let prs = machines::call(&saved, "prs_for_branch", json!({ "cwd": project, "branch": branch }))
            .await
            .map_err(|e| anyhow!("could not read pull requests on {}: {e}", saved.name))?;
        Ok(prs.as_array().into_iter().flatten().find_map(|pr| {
            (pr.get("state")?.as_str()? == "OPEN").then_some(())?;
            Some((pr.get("number")?.as_u64()?, pr.get("url")?.as_str()?.to_string()))
        }))
    }

    /// Runs a prepared request on `machine`, a name or an id, and marks every
    /// session it answers with as that machine's.
    pub async fn forward(machine: &str, forward: &Forward) -> Result<Response> {
        forward_to(&machines::on(machine).await.map_err(anyhow::Error::msg)?, forward).await
    }

    /// [`forward_to`] as one of every machine asked at once: one lately silent
    /// is not waited out again ([`machines::swept`]), and one stopped is never
    /// woken: a listing started every sandbox there was (#2813).
    async fn forward_swept(saved: &machines::Saved, forward: &Forward) -> Result<Response> {
        let answer = machines::swept(saved, "orchestrate", serde_json::to_value(forward)?).await;
        forwarded(saved, answer)
    }

    /// How often a settle waiting on a task machine looks for it gone.
    const GONE_EVERY: std::time::Duration = std::time::Duration::from_secs(3);

    /// [`forward`] for a settle. A task machine is deleted once every session
    /// on it is settled, by this server's `tend` or by the app the moment the
    /// row reads settled, while the far side may still be removing the
    /// worktree. A deleted machine never answers, so the call sat out its
    /// whole budget and failed a settle that had landed (#2218): its going is
    /// the answer instead.
    pub async fn forward_settle(machine: &str, forward: &Forward, settle: &dray_proto::SettleSession) -> Result<Response> {
        let answer = settle_there(machine, forward, settle).await?;
        // A server from before #2336 refuses the flag on a session with no tree
        // and settles nothing, so the settle asked for is sent again without it.
        match answer {
            Response::Error { message } if settle.delete_worktree && message.ends_with(OLD_NO_TREE_REFUSAL) => {
                let plain = dray_proto::SettleSession { delete_worktree: false, ..settle.clone() };
                let mut forward = forward.clone();
                forward.line = encode_line(&Envelope::new(Request::SettleSession(plain.clone())))?.trim_end().to_string();
                Ok(match settle_there(machine, &forward, &plain).await? {
                    Response::Session { session, .. } => {
                        let note = Some(super::no_tree_note(&session.session_id, false));
                        Response::Session { session, note }
                    }
                    other => other,
                })
            }
            answer => Ok(answer),
        }
    }

    /// One settle sent to `machine`, answered by the row as it stood where a
    /// task machine is deleted under the call.
    async fn settle_there(machine: &str, forward: &Forward, settle: &dray_proto::SettleSession) -> Result<Response> {
        let id = settle.session_id.as_str();
        let saved = machines::on(machine).await.map_err(anyhow::Error::msg)?;
        let Some(mark) = saved.byo.clone() else { return forward_to(&saved, forward).await };
        // Read first: once the machine is gone there is nothing to read it from.
        // A stopped one is woken here, or the settle's own wake would run unwatched.
        let read = || async {
            let row = machines::call(&saved, "session_index_item", json!({ "sessionId": id })).await.ok()?;
            serde_json::from_value::<SessionIndexItem>(row).ok()
        };
        let row = match read().await {
            Some(row) => Some(row),
            None if crate::byo_boat::wake_if_stopped(&saved).await => read().await,
            None => None,
        };
        let Some(mut row) = row else { return forward_to(&saved, forward).await };
        let gone = || async {
            !machines::load().await.iter().any(|m| m.id == saved.id) || crate::byo_boat::gone(&mark).await
        };
        match unless_gone(forward_to(&saved, forward), GONE_EVERY, gone).await {
            Some(answer) => answer,
            None => {
                // Whoever deleted it may not have forgotten it here, and a
                // deleted machine's row only ever reads unreachable.
                let _ = machines::remove(&saved.id).await;
                row.archived = true;
                // The machine going took any tree with it; one never there is said so.
                let note = (settle.delete_worktree && !super::owns_worktree(&row))
                    .then(|| super::no_tree_note(id, row.in_place));
                let mut session = summarize(row);
                session.machine = Some(saved.name.clone());
                Ok(Response::Session { session, note })
            }
        }
    }

    /// `call`'s answer, or `None` once `gone`, asked every `every` and again
    /// on a failed answer, says its machine was deleted under it.
    pub(crate) async fn unless_gone<T, G, F>(
        call: impl std::future::Future<Output = Result<T>>,
        every: std::time::Duration,
        gone: G,
    ) -> Option<Result<T>>
    where
        G: Fn() -> F,
        F: std::future::Future<Output = bool>,
    {
        // Its own future in the race, so a slow provider never holds back an
        // answer already in.
        let watch = async {
            loop {
                tokio::time::sleep(every).await;
                if gone().await {
                    return;
                }
            }
        };
        tokio::select! {
            answer = call => match answer {
                Err(_) if gone().await => None,
                answer => Some(answer),
            },
            () = watch => None,
        }
    }

    /// Sends `forward` to `saved` alone, waking it where it is a task machine
    /// stopped for idleness.
    pub(crate) async fn forward_to(saved: &machines::Saved, forward: &Forward) -> Result<Response> {
        let answer = machines::call_once(saved, "orchestrate", serde_json::to_value(forward)?).await;
        // Never sent again, as one that finds its machine stopped is.
        if let (Err(machines::Lost { sent: true, .. }), Some(unsure)) = (&answer, unanswered(&forward.line)) {
            return Ok(Response::error(unsure));
        }
        let answer = match answer {
            Err(_) if crate::byo_boat::wake_if_stopped(saved).await => {
                machines::call(saved, "orchestrate", serde_json::to_value(forward)?).await
            }
            answer => answer.map_err(|lost| lost.why),
        };
        forwarded(saved, answer)
    }

    /// What to say of an issue or comment sent as `line` that got no answer.
    pub(crate) fn unanswered(line: &str) -> Option<&'static str> {
        match serde_json::from_str::<Envelope>(line).ok()?.request {
            Request::Tracker(verb) => verb.unanswered(),
            _ => None,
        }
    }

    /// `saved`'s `answer` to a forwarded request, its rows marked as that machine's.
    fn forwarded(saved: &machines::Saved, answer: Result<serde_json::Value, String>) -> Result<Response> {
        let answer = answer.map_err(|e| {
            match e.starts_with("unknown command") {
                true => anyhow!("{}'s Dray server is too old to take dray requests — update it", saved.name),
                false => anyhow!(e),
            }
        })?;
        let mut response: Response = serde_json::from_value(answer)?;
        let rows: Vec<&mut SessionSummary> = match &mut response {
            Response::Created { session, .. } | Response::Session { session, .. } | Response::Model { session, .. } => {
                vec![session]
            }
            Response::Listed { sessions, .. } => sessions.iter_mut().collect(),
            _ => vec![],
        };
        for row in rows {
            row.machine = Some(saved.name.clone());
        }
        Ok(response)
    }

    /// `dray session set-aside` for a session on `machine`, a name or an id:
    /// written there, or held here when that machine does not answer (#1050).
    /// A machine turned off is held for too — turning it back on lands it.
    pub async fn set_aside(machine: &str, aside: SetAside, app: &Sink) -> Result<Response> {
        let saved = machines::find(&machines::load().await, machine).map_err(anyhow::Error::msg)?;
        // An older flag held here is superseded either way. Dropped first, and
        // behind any flush writing it, so this write lands after it.
        if crate::held_flags::unhold(&aside.session_id).await?.is_some() {
            crate::held_flags::announce(app, Vec::new()).await;
        }
        if !saved.off {
            let forward = prepare(Request::SetAside(aside.clone())).await?;
            match tokio::time::timeout(machines::SWEEP, forward_to(&saved, &forward)).await {
                Ok(Ok(response)) => return Ok(response),
                // A server too old for `orchestrate` still takes the flush's
                // `set_session_flags`, so it is held like any other.
                Ok(Err(e)) => eprintln!("[set aside] holding for {}: {e:#}", saved.name),
                Err(_) => eprintln!("[set aside] holding for {}: no answer", saved.name),
            }
        }
        let held = crate::held_flags::hold(&saved.id, &aside.session_id, aside.aside, None, None, None).await?;
        crate::held_flags::announce(app, Vec::new()).await;
        Ok(Response::Session {
            session: SessionSummary {
                session_id: held.session_id.clone(),
                title: held.session_id,
                cwd: String::new(),
                project_path: String::new(),
                branch: None,
                worktree_name: None,
                own_worktree: None,
                status: "idle".into(),
                modified: held.at,
                parent_session_id: None,
                hidden: false,
                machine: Some(saved.name),
                held: true,
            },
            note: None,
        })
    }

    /// Fills in what only this machine's index knows before a request leaves:
    /// the caller and sender carried whole, a session `--base` turned into the
    /// branch it names, and the project's `origin`.
    pub async fn prepare(mut request: Request) -> Result<Forward> {
        let mut forward = Forward::default();
        let mut project = None;
        match &mut request {
            Request::CreateSession(create) => {
                let parent = parent_of(create.parent_session_id.as_deref()).await?;
                forward.caller = caller(parent.as_ref()).await?;
                // Said outright too, for a far server from before it read
                // `bot_tree` as hiding the task.
                if forward.caller.as_ref().is_some_and(|c| c.bot_tree) {
                    create.hidden = true;
                }
                // A scratch task's folder is the far side's own to make.
                if !create.no_project {
                    project = project_from(create.project_path.as_deref(), parent.as_ref());
                }
                // A path given is the far side's to resolve: canonicalized here,
                // a plain folder like `/tmp` would arrive as macOS's
                // `/private/tmp`. A repo is still found there by its `origin`.
                if create.project_path.is_none() {
                    create.project_path = project.clone();
                }
                // Checked here, since the machine it lands on holds no bots.
                if let Some(project) = &project {
                    refuse_bot_folder(project).await?;
                }
                (create.base, create.base_as_branch) = branch_of(create.base.take(), project.as_deref()).await?;
            }
            Request::CreateDraft(create) => {
                let parent = parent_of(create.parent_session_id.as_deref()).await?;
                forward.caller = caller(parent.as_ref()).await?;
                create.project_path = project_from(create.project_path.as_deref(), parent.as_ref());
                project = create.project_path.clone();
                (create.base, create.base_as_branch) = branch_of(create.base.take(), project.as_deref()).await?;
            }
            Request::StartDraft(start) => {
                forward.caller = caller(parent_of(start.parent_session_id.as_deref()).await?.as_ref()).await?;
            }
            Request::CreateBot(create) => {
                forward.caller = caller(parent_of(create.parent_session_id.as_deref()).await?.as_ref()).await?;
            }
            Request::SendMessage(SendMessage { from_session_id, .. })
            | Request::SendToBot(SendToBot { from_session_id, .. }) => {
                if let Some(from) = sender(from_session_id.as_deref()).await {
                    forward.sender = Some(MessageSender { machine: Some(this_machine().await), ..from });
                }
            }
            Request::ListDrafts(list) => {
                list.project_path = draft_scope_here(list).await;
                list.all = list.project_path.is_none();
                project = list.project_path.clone();
                list.parent_session_id = None;
            }
            Request::ListSessions(list) | Request::ListShares(list) => {
                list.project_path = match list.all {
                    true => None,
                    false => scope_of(list).await?,
                };
                project = list.project_path.clone();
                list.parent_session_id = None;
            }
            _ => {}
        }
        if let Some(path) = project {
            forward.origin = crate::git::origin(&path).await;
        }
        forward.line = encode_line(&Envelope::new(request))?.trim_end().to_string();
        Ok(forward)
    }

    async fn caller(parent: Option<&SessionIndexItem>) -> Result<Option<Caller>> {
        let Some(parent) = parent else { return Ok(None) };
        Ok(Some(Caller {
            session: parent.clone(),
            depth: depth_of(parent).await?,
            bot_tree: crate::bots::in_bot_tree(parent).await,
        }))
    }

    /// A `--base` naming a session here means its branch there, which the far
    /// side can only find if that branch was pushed, and forks. A ref passes as
    /// written, marked as one the far side may work on by name.
    async fn branch_of(base: Option<String>, project: Option<&str>) -> Result<(Option<String>, bool)> {
        match (base, project) {
            (Some(base), Some(project)) if store::get_session_index_item(&base).await?.is_some() => {
                Ok((Some(resolve_base(&base, project).await?.name().to_string()), false))
            }
            (base, _) => {
                let named = base.is_some();
                Ok((base, named))
            }
        }
    }

    /// The name a relayed sender gives this machine, which the far side may
    /// hold under a name of its own.
    async fn this_machine() -> String {
        tokio::task::spawn_blocking(dray_proto::machine_name).await.unwrap_or_else(|_| "another machine".into())
    }

    /// `dray terminal` on a tab the app opened on `machine` in a row of a
    /// session here (#2348): that machine holds it keyed on this session, and
    /// answers its own name for the tab, which goes back with `machine` on it.
    pub async fn terminal_step(machine: &str, step: dray_proto::TerminalRequest) -> Result<Response> {
        let saved = machines::on(machine).await.map_err(anyhow::Error::msg)?;
        let asked = step.tab.clone().unwrap_or_default();
        let forward = prepare(Request::Terminal(step)).await?;
        Ok(match forward_to(&saved, &forward).await.map_err(|e| anyhow!("{machine}: {e:#}"))? {
            Response::Terminal { output, tab } => {
                let tab = tab.unwrap_or(asked);
                let named = crate::terminal::elsewhere_name(&tab, machine);
                // A `run` that outlived its wait names its tab for the next step.
                let output = output.replace(&format!("--tab \"{tab}\""), &format!("--tab \"{named}\""));
                Response::Terminal { output, tab: Some(named) }
            }
            Response::Error { message } if message.starts_with("no session") => {
                Response::error(format!("this session has no terminals on {machine}"))
            }
            Response::Error { message } => Response::error(format!("{machine}: {message}")),
            other => other,
        })
    }

    /// The tabs every other machine holds for session `id`, each named with
    /// its machine as [`terminal_step`] takes it, and the machines not asked,
    /// each as (name, why): turned off, or not answering. Machines the app
    /// opens no terminal on are left out: a Cloud or sandbox task's machine
    /// is its task's own.
    pub async fn terminals(id: &str) -> (Vec<String>, Vec<(String, String)>) {
        let list: Vec<_> = machines::load()
            .await
            .into_iter()
            .filter(|m| m.byo.is_none() && (m.cloud.is_none() || m.cloud_bot))
            .collect();
        // By id where two share a name, so the name it prints finds it again.
        let named = |m: &machines::Saved| match list.iter().filter(|o| o.name == m.name).count() {
            1 => m.name.clone(),
            _ => m.id.clone(),
        };
        let (on, off): (Vec<_>, Vec<_>) = list.iter().partition(|m| !m.off);
        let mut unasked: Vec<(String, String)> = off.iter().map(|m| (named(m), "turned off".to_string())).collect();
        let Ok(forward) = prepare(Request::Terminal(dray_proto::TerminalRequest {
            session_id: id.to_string(),
            action: dray_proto::TerminalAction::List,
            tab: None,
        }))
        .await
        else {
            return (Vec::new(), unasked);
        };
        let asks = on.iter().map(|m| tokio::time::timeout(machines::SWEEP, forward_swept(m, &forward)));
        let answers = futures_util::future::join_all(asks).await;
        let mut tabs = Vec::new();
        for (m, answer) in on.iter().zip(answers) {
            let name = named(m);
            let why = match answer {
                Ok(Ok(Response::Terminal { output, .. })) => {
                    tabs.extend(output.lines().filter_map(|line| {
                        let (tab, state) = line.split_once('\t')?;
                        Some(format!("{}\t{state}", crate::terminal::elsewhere_name(tab, &name)))
                    }));
                    continue;
                }
                // None there, or a server from before it held tabs for a session elsewhere.
                Ok(Ok(Response::Error { message })) if message.starts_with("no session") => continue,
                Ok(Ok(Response::Error { message })) => message,
                Ok(Ok(_)) => "answered something else".to_string(),
                Ok(Err(e)) => format!("{e:#}"),
                Err(_) => "did not answer in time".to_string(),
            };
            let why = why.strip_prefix(&format!("{}: ", m.name)).map(str::to_string).unwrap_or(why);
            unasked.push((name, why));
        }
        (tabs, unasked)
    }

    /// `why` machine `name` failed, naming it once: some errors carry the name
    /// already, before a colon, as their own subject, or both.
    pub(crate) fn named_once(name: &str, why: &str) -> String {
        let why = why.strip_prefix(&format!("{name}: ")).unwrap_or(why);
        match why.strip_prefix(name).is_some_and(|rest| rest.starts_with([' ', '\''])) {
            true => why.to_string(),
            false => format!("{name}: {why}"),
        }
    }

    /// `session ls --machine all`: this machine's sessions, then each
    /// connected one's, every row naming where it runs.
    pub async fn list_everywhere(list: ListSessions) -> Result<Response> {
        let forward = prepare(Request::ListSessions(list.clone())).await?;
        let Response::Listed { mut sessions, .. } = list_sessions(list).await? else {
            bail!("listing this machine's sessions answered something else");
        };
        let list: Vec<_> = machines::load().await.into_iter().filter(|m| !m.off).collect();
        let asks = list.iter().map(|m| tokio::time::timeout(machines::SWEEP, forward_swept(m, &forward)));
        let mut unanswered = Vec::new();
        for (machine, answer) in list.iter().zip(futures_util::future::join_all(asks).await) {
            match answer {
                Ok(Ok(Response::Listed { sessions: theirs, .. })) => sessions.extend(theirs),
                Ok(Ok(Response::Error { message })) => unanswered.push(format!("{}: {message}", machine.name)),
                Ok(Ok(_)) => unanswered.push(format!("{}: answered something else", machine.name)),
                Ok(Err(e)) => unanswered.push(named_once(&machine.name, &format!("{e:#}"))),
                Err(_) => unanswered.push(format!("{}: did not answer in time", machine.name)),
            }
        }
        Ok(Response::Listed { sessions, unanswered })
    }
}

/// Answers a request from an MCP assistant with full access, which has this
/// machine's `dray` in all but these: what hands out a secret, what moves the
/// server's own address, link or guest list, and so who else gets in.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub async fn answer_assistant(request: Request, app: &Sink) -> Response {
    if !for_assistants(&request) {
        return Response::error("not an assistant's to ask");
    }
    route(request, app).await.unwrap_or_else(|e| Response::error(format!("{e:#}")))
}

/// Named one by one, so a request added later is refused until someone has
/// asked what it hands out.
#[cfg(any(feature = "serve", feature = "desktop"))]
fn for_assistants(request: &Request) -> bool {
    match request {
        Request::OnMachine(on) => !matches!(*on.request, Request::OnMachine(_)) && for_assistants(&on.request),
        // A token given in a chat is a token in a chat.
        Request::AddServer(add) => add.token.is_none(),
        Request::Sandbox(call) => {
            !matches!(call.verb, dray_proto::SandboxRequest::Connect { .. } | dray_proto::SandboxRequest::SignInCode { .. })
        }
        Request::CreateSession(_)
        | Request::ListSessions(_)
        | Request::SendMessage(_)
        | Request::LinkIssues(_)
        | Request::Browser(_)
        | Request::CreateDraft(_)
        | Request::ListDrafts(_)
        | Request::RemoveDraft(_)
        | Request::StartDraft(_)
        | Request::Share(_)
        | Request::ListServers
        | Request::RemoveServer(_)
        | Request::RenameServer(_)
        | Request::SetServerOn(_)
        | Request::RenameSession(_)
        | Request::StopSession(_)
        | Request::SettleSession(_)
        | Request::SetAside(_)
        | Request::CreateBot(_)
        | Request::ListBots
        | Request::RenameBot(_)
        | Request::RemoveBot(_)
        | Request::SendToBot(_)
        | Request::SetModel(_)
        | Request::AddRoutine(_)
        | Request::ListRoutines(_)
        | Request::SetRoutinePaused(_)
        | Request::RemoveRoutine(_)
        | Request::RunRoutine(_)
        | Request::DetachSession(_)
        | Request::AttachSession(_)
        | Request::ListSecrets
        | Request::ListTranscription
        | Request::DownloadTranscription(_)
        | Request::CancelTranscriptionDownload(_)
        | Request::DeleteTranscription(_)
        | Request::SelectTranscription(_)
        | Request::AddLibraryItem(_)
        | Request::ListLibrary(_)
        | Request::RemoveLibraryItem(_)
        | Request::BotMemory(_)
        | Request::Plugin(_)
        | Request::Terminal(_) => true,
        _ => false,
    }
}

/// The machine holding session `id`, for a tool about one that isn't here.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub async fn holder_of(id: &str) -> Option<String> {
    match elsewhere::locate(id).await {
        elsewhere::Located::On(machine) => Some(machine),
        elsewhere::Located::Missing(_) => None,
    }
}

#[cfg(any(feature = "serve", feature = "desktop"))]
fn linked_org(org: crate::org_link::LinkedOrg, site: String) -> dray_proto::LinkedOrg {
    dray_proto::LinkedOrg { name: org.name, slug: org.slug, site }
}

/// A request's answer on the heap, so whatever awaits it holds a pointer.
type Job<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Response>> + Send + 'a>>;

/// Builds a future in a frame of its own and hands it back on the heap
/// (#2286). An unoptimized build gives every await's future a stack slot of
/// its own in the caller, so built inline `dispatch`'s arms made a 640 KB
/// frame, `route_to` and `route_here` held 540 KB more between them, and a
/// create took over 1.75 MB of the 2 MiB worker stack.
#[inline(never)]
fn job<'a, F: std::future::Future<Output = Result<Response>> + Send + 'a>(make: impl FnOnce() -> F) -> Job<'a> {
    Box::pin(make())
}

/// Answers a request on this machine. Each arm is a [`job`], so the match
/// costs its caller a pointer, whichever arm runs.
fn dispatch(request: Request, app: &Sink) -> Job<'_> {
    match request {
        Request::CreateSession(create) => job(move || create_session(create, None, app)),
        Request::ListSessions(list) => job(move || list_sessions(list)),
        Request::SendMessage(send) => job(move || send_message(send, None, app)),
        Request::LinkIssues(link) => job(move || link_issues(link, app)),
        Request::CreateDraft(create) => job(move || create_draft(create, None, app)),
        Request::ListDrafts(list) => job(move || list_drafts(list)),
        Request::RemoveDraft(draft) => job(move || async move { remove_draft(&draft.id, app).await }),
        Request::StartDraft(start) => job(move || start_draft(start, None, app)),
        Request::AddVideo(video) => job(move || add_video(video, false)),
        Request::AddImage(image) => job(move || add_video(image, true)),
        Request::MergeCard(card) => job(move || post_merge_card(card, app)),
        Request::IssueCard(card) => job(move || crate::issues::card::post(card, app)),
        Request::RequestSecret(ask) => job(move || crate::secrets::request(ask, app)),
        Request::SecretPath(_) => job(|| async { crate::secrets::path_gone() }),
        Request::GetSecret(get) => job(move || async move { crate::secrets::get(&get.grant).await }),
        Request::ListSecrets => job(move || crate::secrets::list()),
        Request::Sandbox(sandbox) => {
            job(move || async move { Ok(crate::byo_boat::sandbox_cli::answer(sandbox).await) })
        }
        Request::Plugin(plugin) => job(move || async move {
            let changes = !matches!(plugin, PluginRequest::List | PluginRequest::Listing { .. } | PluginRequest::Check { .. });
            let answer = crate::byo_boat::sandbox_cli::answer_plugin(plugin).await;
            // The app's own installs refresh themselves; the CLI's land behind it.
            if changes && matches!(answer, Response::Plugin { .. }) {
                app.emit(crate::byo_boat::PLUGINS_CHANGED, ()).ok();
            }
            Ok(answer)
        }),
        Request::Tracker(verb) => job(move || async move {
            let changes = matches!(verb, TrackerRequest::Connect { .. } | TrackerRequest::Disconnect { .. });
            let answer = issues::cli::answer(verb).await;
            if changes && matches!(answer, Response::Tracker { .. }) {
                app.emit(crate::byo_boat::PLUGINS_CHANGED, ()).ok();
            }
            Ok(answer)
        }),
        Request::GithubToken => job(move || async move {
            crate::cloud_machine::github_token(None)
                .await
                .map(|(token, expires_at)| Response::GithubToken { token, expires_at })
        }),
        Request::GithubRepoToken(ask) => job(move || async move {
            crate::cloud_machine::github_token(Some(ask.repo))
                .await
                .map(|(token, expires_at)| Response::GithubToken { token, expires_at })
        }),
        Request::CancelSecret(cancel) => job(move || crate::secrets::cancel(cancel, app)),
        request @ (Request::ListTranscription
        | Request::DownloadTranscription(_)
        | Request::CancelTranscriptionDownload(_)
        | Request::DeleteTranscription(_)
        | Request::SelectTranscription(_)) => job(move || crate::transcription::answer_cli(request, app)),
        Request::React(react) => job(move || async move {
            let chat = store::get_session_index_item(&react.session_id)
                .await?
                .with_context(|| format!("no session {}", react.session_id))?;
            let payload = crate::bots::react::reaction(&chat.session_id, &chat.cwd, &react.emoji).await?;
            let emoji = crate::bots::react::emoji(&react.emoji).unwrap_or_default().to_string();
            // Logged, not posted: a reaction is the bot saying nothing, so its
            // turn stays a silent one and raises no Done.
            manager().log_event(&chat.session_id, chat.harness, payload, app).await?;
            Ok(Response::Reacted { emoji })
        }),
        Request::SetNeed(need) => job(move || async move {
            let text = Some(need.need.trim().to_string()).filter(|t| !t.is_empty());
            crate::store::set_session_need(&need.session_id, text)
                .await?
                .with_context(|| format!("no session {}", need.session_id))?;
            announce_change(std::slice::from_ref(&need.session_id), app).await;
            answer_session(&need.session_id).await
        }),
        Request::AskQuestion(ask) => job(move || async move {
            crate::store::get_session_index_item(&ask.session_id)
                .await?
                .with_context(|| format!("no session {}", ask.session_id))?;
            let question = ask.question.trim();
            if question.is_empty() {
                bail!("say what you are asking: dray ask \"<question>\"");
            }
            let filed = crate::questions::file_question(
                &ask.session_id,
                question,
                crate::questions::QuestionSource::Filed,
                None,
                app,
            );
            let mut questions = vec![filed.clone()];
            questions.extend(crate::questions::for_session(&ask.session_id).into_iter().filter(|q| q.id != filed.id));
            Ok(Response::Questions { questions: questions.iter().map(crate::questions::summary).collect() })
        }),
        Request::CloseQuestion(close) => job(move || async move {
            let id = close.id.as_deref().context("name the question: dray ask done <id>")?;
            // Already gone is done too: the reader's reply or dismissal closes
            // one before the agent thinks to, and an error there only confuses it.
            crate::questions::close_question(&close.session_id, id, app);
            Ok(Response::Questions {
                questions: crate::questions::for_session(&close.session_id).iter().map(crate::questions::summary).collect(),
            })
        }),
        Request::ReadMessage(read) => job(move || async move {
            let id = read.id.trim();
            let text = match crate::store::find_message(&read.session_id, id).await? {
                Some(text) => text,
                // A question still open that no reply has named yet.
                None => crate::questions::for_session(&read.session_id)
                    .into_iter()
                    .find(|q| q.id == id)
                    .map(|q| q.text)
                    .with_context(|| format!("no message {id} in session {}", read.session_id))?,
            };
            Ok(Response::Message { text })
        }),
        Request::ListQuestions(list) => job(move || async move {
            let questions = crate::questions::for_session(&list.session_id);
            Ok(Response::Questions { questions: questions.iter().map(crate::questions::summary).collect() })
        }),
        Request::Share(share) => job(move || share_port(share)),
        Request::ListShares(list) => job(move || list_shares(list)),
        Request::SetModel(set) => job(move || set_model(set, app)),
        Request::RenameSession(rename) => job(move || async move {
            crate::rename_session(rename.session_id.clone(), rename.title, app.clone()).await?;
            answer_session(&rename.session_id).await
        }),
        Request::StopSession(stop) => job(move || async move {
            crate::interrupt_session(&stop.session_id, app.clone()).await?;
            answer_session(&stop.session_id).await
        }),
        Request::SettleSession(settle) => job(move || settle_session(settle, app)),
        Request::DetachSession(detach) => job(move || async move { detach_session(&detach.session_id, app).await }),
        Request::AttachSession(attach) => job(move || async move {
            match attach_to_bot(&attach.session_id, &attach.bot, app).await? {
                Attached::Here(item) => Ok(Response::Session { session: summarize(item), note: None }),
                Attached::There(session) => Ok(Response::Session { session, note: None }),
            }
        }),
        Request::CreateBot(create) => job(move || create_bot(create, None, app)),
        Request::ListBots => job(move || async move {
            let items = store::read_index().await?;
            let mut summaries = Vec::new();
            for bot in bots::list_bots().await? {
                summaries.push(bots::listing(bot, &items).await);
            }
            Ok(Response::Bots { bots: summaries })
        }),
        Request::RenameBot(rename) => job(move || async move {
            let bot = bots::rename_bot(&rename.bot, &rename.name, app).await?;
            app.emit(bots::BOTS_CHANGED, ()).ok();
            Ok(Response::Bot { bot: bots::summary(bot).await })
        }),
        Request::RemoveBot(remove) => job(move || async move {
            let bot = bots::find_bot(&remove.bot).await?;
            let summary = bots::summary(bot.clone()).await;
            bots::delete_bot(bot.id, app.clone()).await?;
            app.emit(bots::BOTS_CHANGED, ()).ok();
            Ok(Response::Bot { bot: summary })
        }),
        Request::SendToBot(send) => job(move || send_to_bot(send, None, None, app)),
        Request::BotMemory(ask) => job(move || bots::recall::answer(ask, app)),
        Request::AddRoutine(add) => job(move || async move {
            let bot = crate::routines::bot_for(add.bot.as_deref(), add.from_session_id.as_deref())
                .await?
                .context("pass --bot: this isn't a bot's chat")?;
            let checked = add.check.as_deref().is_some_and(|c| !c.trim().is_empty());
            let schedule = crate::routines::Schedule::parse(
                add.every.as_deref(),
                add.at.as_deref(),
                add.days.as_deref(),
                checked,
            )?;
            let routine = crate::routines::add(&bot, &add.name, &add.prompt, schedule, add.check).await?;
            crate::analytics::routine_added(routine.schedule.every_minutes.is_some(), routine.check.is_some());
            app.emit(crate::routines::ROUTINES_CHANGED, ()).ok();
            Ok(Response::Routine { routine: routine_summary(routine).await })
        }),
        Request::ListRoutines(scope) => job(move || async move {
            let bot = crate::routines::bot_for(scope.bot.as_deref(), scope.from_session_id.as_deref()).await?;
            let mut routines = Vec::new();
            for routine in crate::routines::list(bot.as_ref().map(|b| b.id.as_str())).await? {
                routines.push(routine_summary(routine).await);
            }
            Ok(Response::Routines { routines })
        }),
        Request::SetRoutinePaused(set) => job(move || async move {
            let bot = crate::routines::bot_for(None, set.from_session_id.as_deref()).await?;
            let routine =
                crate::routines::set_paused(&set.routine, bot.as_ref().map(|b| b.id.as_str()), set.paused).await?;
            app.emit(crate::routines::ROUTINES_CHANGED, ()).ok();
            Ok(Response::Routine { routine: routine_summary(routine).await })
        }),
        Request::RemoveRoutine(remove) => job(move || async move {
            let bot = crate::routines::bot_for(None, remove.from_session_id.as_deref()).await?;
            let routine = crate::routines::remove(&remove.routine, bot.as_ref().map(|b| b.id.as_str())).await?;
            app.emit(crate::routines::ROUTINES_CHANGED, ()).ok();
            Ok(Response::Routine { routine: routine_summary(routine).await })
        }),
        Request::AddLibraryItem(add) => job(move || async move {
            let bot = crate::routines::bot_for(add.bot.as_deref(), add.from_session_id.as_deref())
                .await?
                .context("pass --bot: this isn't a bot's chat")?;
            let item = crate::library::add(&bot, &add.target, add.title.as_deref()).await?;
            app.emit(crate::library::LIBRARY_CHANGED, ()).ok();
            Ok(Response::LibraryItem { item: library_summary(&bot, item) })
        }),
        Request::ListLibrary(scope) => job(move || async move {
            let bot = crate::routines::bot_for(scope.bot.as_deref(), scope.from_session_id.as_deref())
                .await?
                .context("pass --bot: this isn't a bot's chat")?;
            let library = crate::library::read(&bot).await?;
            let docs = library.docs.into_iter().map(|d| dray_proto::LibraryItemSummary {
                id: None,
                bot: bot.name.clone(),
                kind: "doc".into(),
                target: d.path,
                title: d.title,
                added: d.modified,
            });
            let items = library.items.into_iter().map(|i| library_summary(&bot, i)).chain(docs).collect();
            Ok(Response::LibraryItems { items })
        }),
        Request::RemoveLibraryItem(remove) => job(move || async move {
            let bot = crate::routines::bot_for(remove.bot.as_deref(), remove.from_session_id.as_deref())
                .await?
                .context("pass --bot: this isn't a bot's chat")?;
            let item = crate::library::remove(&bot, &remove.item).await?;
            app.emit(crate::library::LIBRARY_CHANGED, ()).ok();
            Ok(Response::LibraryItem { item: library_summary(&bot, item) })
        }),
        Request::RunRoutine(run) => job(move || async move {
            let bot = crate::routines::bot_for(None, run.from_session_id.as_deref()).await?;
            let routine = crate::routines::run_now(&run.routine, bot.as_ref().map(|b| b.id.as_str())).await?;
            Ok(Response::Routine { routine: routine_summary(routine).await })
        }),
        #[cfg(any(feature = "serve", feature = "desktop"))]
        Request::SetRemoteAccess(set) => job(move || async move {
            let now = crate::remote_access::set_remote_access(app.clone(), set.on, set.tailscale).await.map_err(anyhow::Error::msg)?;
            Ok(Response::RemoteAccess { on: now.on })
        }),
        #[cfg(any(feature = "serve", feature = "desktop"))]
        Request::ShareMachines(share) => job(move || async move {
            let now = crate::machines::set_sharing(share.on).await.map_err(anyhow::Error::msg)?;
            let names = now["machines"].as_array().into_iter().flatten();
            let machines = names.filter_map(|m| m["name"].as_str().map(str::to_string)).collect();
            Ok(Response::MachinesShared { on: share.on, machines })
        }),
        #[cfg(any(feature = "serve", feature = "desktop"))]
        Request::Login => job(move || async move {
            let pending = crate::org_link::start(app.clone()).await.map_err(anyhow::Error::msg)?;
            Ok(Response::LinkPending {
                url: pending.url,
                short_url: pending.short_url,
                code: pending.code,
                expires_in_secs: pending.expires_in_secs,
            })
        }),
        #[cfg(any(feature = "serve", feature = "desktop"))]
        Request::LinkStatus => job(move || async move {
            let state = crate::org_link::state(app).await;
            Ok(Response::LinkStatus {
                linked: state.linked.map(|l| linked_org(l.org, l.site)),
                pending: state.pending.is_some(),
                error: state.error,
            })
        }),
        #[cfg(any(feature = "serve", feature = "desktop"))]
        Request::Logout => job(move || async move {
            let done = crate::org_link::unlink(app.clone()).await.map_err(anyhow::Error::msg)?;
            Ok(Response::Unlinked { org: linked_org(done.org, done.site), warning: done.warning })
        }),
        Request::SetAside(aside) => job(move || async move {
            crate::set_session_flags(&aside.session_id, None, None, None, Some(aside.aside), app.clone()).await?;
            answer_session(&aside.session_id).await
        }),
        // The shell runs on this server whether or not a window is open.
        Request::Terminal(step) => job(move || crate::terminal::answer_cli(step, app)),
        mut on_screen => job(move || async move {
            // Resolved here, where the index lives, before the step goes to
            // the app's CEF or a headless Chromium.
            if let Request::Browser(step) = &mut on_screen {
                step.session_id = crate::bots::browser_owner(&step.session_id).await;
            }
            #[cfg(any(feature = "serve", feature = "desktop"))]
            if crate::is_server() && crate::serve::beside_app() {
                return ask_app(on_screen).await;
            }
            answer_on_screen(on_screen).await
        }),
    }
}

/// An app's own server hands it what lives there: browser steps while the
/// app runs Chromium, and the machine list while the app is open, since the
/// app holds that list in memory and rewrites the file whole. See
/// MAC-SERVER-PLAN.md.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub(crate) async fn ask_app(request: Request) -> Result<Response> {
    let browser = match &request {
        Request::Browser(browser) => Some(browser.clone()),
        _ => None,
    };
    if let Some(browser) = browser.clone().filter(|_| !crate::serve::host_browser()) {
        return browse(browser).await;
    }
    match crate::serve::host_call("request", serde_json::to_value(&request)?).await {
        Some(Ok(answer)) => Ok(serde_json::from_value(answer)?),
        Some(Err(err)) => Ok(Response::error(err.as_str().map(str::to_string).unwrap_or_else(|| err.to_string()))),
        // No app, or it left between the two questions: the file is this
        // server's alone until the app opens again and reads it.
        None => answer_on_screen(request).await,
    }
}

/// What the Mac's server asks of the app it hosts, answered in the app.
#[cfg(feature = "desktop")]
pub async fn answer_host(cmd: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
    if let Some(reply) = crate::transcription::answer_host(cmd, &args).await {
        return reply;
    }
    match cmd {
        "request" => {
            let request: Request = serde_json::from_value(args).map_err(|e| e.to_string())?;
            let response = answer_on_screen(request).await.unwrap_or_else(|e| Response::error(format!("{e:#}")));
            serde_json::to_value(response).map_err(|e| e.to_string())
        }
        "reload_servers" => {
            crate::servers::reload().await;
            Ok(serde_json::Value::Null)
        }
        "island_links" => serde_json::to_value(crate::servers::island_links()).map_err(|e| e.to_string()),
        // `dray session new --machine cloud`, which the server cannot start
        // itself: the cloud connections and their `servers.json` rows are the app's.
        "start_cloud_machine" => {
            let kind = args["kind"].as_str().map(str::to_string);
            let task = args["task"].as_str().map(str::to_string);
            let repo = args["repo"].as_str().map(str::to_string);
            if repo.is_none() && kind.as_deref() != Some("bot") {
                return Err("start_cloud_machine wants a repo".into());
            }
            let org = args["org"].as_str().map(str::to_string);
            // A start naming no size, a bot's say, gets the one Settings › Cloud keeps for them.
            let size = match args["size"].as_str() {
                Some(size) => Some(size.to_string()),
                None => crate::servers::cloud_bot_size().await,
            };
            crate::servers::start_cloud_machine(repo, org, size, kind, task).await.map(serde_json::Value::from)
        }
        "drop_cloud_machine" => {
            let id = args["id"].as_str().ok_or("drop_cloud_machine wants an id")?.to_string();
            crate::servers::drop_cloud_machine(id).await.map(|()| serde_json::Value::Null)
        }
        // The island's Extend, on a timer only the app is reading.
        "extend_boat" => {
            let id = args["id"].as_str().ok_or("extend_boat wants an id")?.to_string();
            let minutes = args["minutes"].as_u64().ok_or("extend_boat wants minutes")? as u32;
            crate::servers::extend_boat(id, minutes).await.map(|()| serde_json::Value::Null)
        }
        "show_session" => {
            let id = args["sessionId"].as_str().ok_or("show_session wants a sessionId")?;
            let app = crate::transcription::app().ok_or("Dray is not ready yet.")?;
            crate::notifications::activate(app, id);
            Ok(serde_json::Value::Null)
        }
        // Only while the window has focus: the island opens on Dray's pick when
        // tapped over Dray, and asking here rather than by bundle id there also
        // covers `tauri dev`, whose bare binary has none.
        "selected_session" => {
            use tauri::Manager;
            let app = crate::transcription::app().ok_or("Dray is not ready yet.")?;
            let focused = app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false);
            Ok(serde_json::json!(focused.then(crate::apps::app_selection).flatten()))
        }
        "close_session" => {
            #[cfg(feature = "cef")]
            if let Some(id) = args["sessionId"].as_str() {
                crate::cef::close_session(id);
            }
            Ok(serde_json::Value::Null)
        }
        _ => Err(format!("the app does not answer {cmd}")),
    }
}

/// Requests answered where the screen is: the browser, and the machine list —
/// the app's own in the app, else this server's file.
async fn answer_on_screen(request: Request) -> Result<Response> {
    match request {
        Request::Browser(browser) => browse(browser).await,
        #[cfg(feature = "desktop")]
        list if !crate::is_server() => server_list::answer(list).await,
        #[cfg(any(feature = "serve", feature = "desktop"))]
        list => machine_list(list).await,
        #[cfg(not(any(feature = "serve", feature = "desktop")))]
        other => bail!("{other:?} is not answered here"),
    }
}

/// `dray machine` on a server with no app to ask: a Linux `dray-serve`, a
/// headless Mac, the Mac's own server while the window is closed.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn machine_list(request: Request) -> Result<Response> {
    use crate::machines;
    let summarize = |row: machines::Row| {
        let sandbox = match (&row.saved.cloud, row.saved.boat.is_some() || row.saved.byo.is_some()) {
            (Some(_), _) => Some("cloud".to_string()),
            (None, true) => Some("boat".to_string()),
            (None, false) => None,
        };
        // A sandbox is Linux whether or not it has said so yet.
        let os = row.saved.os.clone().or_else(|| sandbox.as_ref().map(|_| "linux".to_string()));
        dray_proto::ServerSummary {
            address: row.saved.address(),
            id: row.saved.id,
            name: row.saved.name,
            status: row.status.into(),
            error: row.error,
            unfinished: Vec::new(),
            os,
            sandbox,
        }
    };
    let row = match request {
        Request::ListServers => {
            return Ok(Response::Servers { servers: machines::list().await.into_iter().map(summarize).collect() });
        }
        Request::AddServer(add) => machines::add(add.name, add.address, add.token).await,
        Request::RemoveServer(server) => {
            // Read first: what the app kept of it goes once it is off the list.
            let unfinished = match machines::find(&machines::load().await, &server.name) {
                Ok(saved) => machines::unfinished(&saved.id).await,
                Err(_) => Vec::new(),
            };
            let row = machines::remove(&server.name).await.map_err(anyhow::Error::msg)?;
            return Ok(Response::Server { server: dray_proto::ServerSummary { unfinished, ..summarize(row) } });
        }
        Request::RenameServer(rename) => machines::rename(&rename.name, &rename.new_name).await,
        Request::SetServerOn(set) => machines::set_on(&set.name, set.on).await,
        other => bail!("{other:?} is not answered here"),
    };
    Ok(Response::Server { server: summarize(row.map_err(anyhow::Error::msg)?) })
}

/// `dray machine`, through Settings → Servers' own commands, so the CLI is
/// refused exactly where the Add dialog would be and the page hears the same
/// `servers_changed`.
#[cfg(feature = "desktop")]
mod server_list {
    use crate::servers::{self, ServerInfo, ServerKind, ServerStatus};
    use anyhow::{bail, Context, Result};
    use dray_proto::{AddServer, Request, Response, ServerSummary};

    pub async fn answer(request: Request) -> Result<Response> {
        match request {
            Request::AddServer(add) => self::add(add).await,
            Request::ListServers => Ok(Response::Servers { servers: servers::list_servers().into_iter().map(summarize).collect() }),
            Request::RemoveServer(server) => remove(&server.name).await,
            Request::RenameServer(rename) => self::rename(rename).await,
            Request::SetServerOn(set) => set_on(set).await,
            other => bail!("{other:?} is not answered here"),
        }
    }

    async fn add(add: AddServer) -> Result<Response> {
        let name = Some(add.name);
        let added = match add.token {
            Some(token) => servers::add_server(add.address, token, name, None).await.map_err(anyhow::Error::msg)?,
            None => {
                // The whole login, port and user included: `[box]:2222` is the
                // key the add needs trusted, not `box`'s.
                let login = crate::ssh::parse(&add.address).map(|t| t.line()).unwrap_or_else(|_| add.address.clone());
                servers::add_ssh_server(add.address, name, None)
                    .await
                    .map_err(|f| anyhow::anyhow!(crate::machines::explain(f, &login)))?
            }
        };
        Ok(Response::Server { server: summarize(added) })
    }

    /// By name, or by id where two servers share one. An id wins outright, or
    /// a server renamed to another's id would make the cure ambiguous too.
    fn find(name: &str) -> Result<ServerInfo> {
        let list = servers::list_servers();
        if let Some(server) = list.iter().find(|s| s.id == name) {
            return Ok(server.clone());
        }
        let mut matches: Vec<_> = list.into_iter().filter(|s| s.name == name).collect();
        match matches.len() {
            0 => bail!("no server named {name}"),
            1 => Ok(matches.remove(0)),
            n => bail!(
                "{n} servers are named {name} — name one by id: {}",
                matches.iter().map(|s| s.id.as_str()).collect::<Vec<_>>().join(", ")
            ),
        }
    }

    fn current(id: &str) -> Result<ServerInfo> {
        servers::list_servers().into_iter().find(|s| s.id == id).context("the server was removed meanwhile")
    }

    /// Takes the token with it.
    async fn remove(name: &str) -> Result<Response> {
        let server = find(name)?;
        // Before the removal, which deletes the list it is read from.
        let unfinished = crate::machines::unfinished(&server.id).await;
        servers::remove_server(server.id.clone()).await.map_err(anyhow::Error::msg)?;
        Ok(Response::Server { server: ServerSummary { unfinished, ..summarize(server) } })
    }

    async fn rename(rename: dray_proto::RenameServer) -> Result<Response> {
        let id = find(&rename.name)?.id;
        servers::rename_server(id.clone(), rename.new_name).await.map_err(anyhow::Error::msg)?;
        Ok(Response::Server { server: summarize(current(&id)?) })
    }

    /// On waits for the attempt to settle, so `dray machine connect` answers
    /// whether it connected rather than "connecting". A whole SSH connect is
    /// capped at 45s; past that the answer is the row as it stands.
    async fn set_on(set: dray_proto::SetServerOn) -> Result<Response> {
        let id = find(&set.name)?.id;
        servers::set_server_on(id.clone(), set.on).await.map_err(anyhow::Error::msg)?;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(50);
        while set.on && current(&id)?.status == ServerStatus::Connecting && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        Ok(Response::Server { server: summarize(current(&id)?) })
    }

    fn summarize(server: ServerInfo) -> ServerSummary {
        let status = match server.on {
            true => serde_json::to_value(server.status).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
            false => "off".to_string(),
        };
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
            status,
            error: server.error,
            unfinished: Vec::new(),
            os: os.map(str::to_string),
            sandbox: sandbox.map(str::to_string),
        }
    }
}

/// `dray share`: a public link to one of the session's dev servers, made on
/// this machine. Every verb answers the session's links after it.
async fn share_port(request: dray_proto::ShareRequest) -> Result<Response> {
    use dray_proto::ShareAction;
    let session = request.session_id;
    let done = match request.action {
        ShareAction::Start { port } => crate::share::start(&session, port, "cli").await.map(drop),
        ShareAction::Stop { port } => Ok(crate::share::stop(&session, port)),
        ShareAction::List => Ok(()),
    };
    Ok(match done {
        Ok(()) => Response::Shared { shares: crate::share::list(Some(&session)) },
        Err(message) => Response::error(message),
    })
}

/// `dray share ls`: links in the caller's project, or every one with `--all`.
async fn list_shares(list: ListSessions) -> Result<Response> {
    let scope = scope_of(&list).await?;
    let items = store::list_session_index_items(false).await?;
    let shares = crate::share::list(None)
        .into_iter()
        .filter(|s| {
            scope.as_deref().is_none_or(|p| {
                items.iter().any(|i| i.session_id == s.session_id && i.project_path == p)
            })
        })
        .collect();
    Ok(Response::Shared { shares })
}

/// Settles or unsettles through the sidebar's own command, which also stops
/// a settled session's processes and carries its hidden children along.
/// Refuses to settle the caller, anything above it, or a bot's own chat:
/// each stops the agent asking mid-command (#1881).
async fn settle_session(settle: dray_proto::SettleSession, app: &Sink) -> Result<Response> {
    let id = settle.session_id.as_str();
    let item = store::get_session_index_item(id).await?.with_context(|| format!("no session {id}"))?;
    if settle.settled {
        if let Some(caller) = settle.from_session_id.as_deref() {
            if caller == id {
                bail!("session {id} is the one asking — a session cannot settle itself");
            }
            if store::hidden_descendants(id).await?.iter().any(|d| d == caller) {
                bail!("session {id} is above the one asking, and settling it would stop you too");
            }
        }
        if bots::is_bot_chat(&item).await {
            bail!("session {id} is a bot's own chat — only the user settles that, from the app");
        }
    }
    // A turn running is refused inside, under the lock a send holds (#2123).
    crate::set_session_flags(id, Some(settle.settled), None, None, None, app.clone()).await?;
    let delete = settle.settled && settle.delete_worktree;
    // The flag is a cleanup, so a session with no tree settles all the same:
    // bots pass it to every finished task, and a refusal left them unsettled.
    // A task machine's task works in its checkout, and the machine itself is
    // what goes once its tasks settle (#1927).
    let note = (delete && !owns_worktree(&item)).then(|| no_tree_note(id, item.in_place));
    if delete && note.is_none() {
        let removed = manager().remove_worktree(id).await;
        // Removal moves `cwd` out of each tree, hidden children's first, so even
        // a refusal partway has entries past what the settle announced.
        let mut moved = vec![id.to_string()];
        moved.extend(store::hidden_descendants(id).await?);
        announce_change(&moved, app).await;
        removed.context("settled, but the worktree was not deleted")?;
    }
    let item = store::get_session_index_item(id).await?.with_context(|| format!("no session {id}"))?;
    Ok(Response::Session { session: summarize(item), note })
}

/// Whether the session runs in a worktree of its own that is still there.
fn owns_worktree(item: &SessionIndexItem) -> bool {
    item.worktree_name.is_some() && !item.worktree_removed
}

/// The tail of what a server before #2336 answered `settle --delete-worktree`
/// on a session with no tree, settling nothing.
const OLD_NO_TREE_REFUSAL: &str = "has no worktree of its own to delete";

/// What `settle --delete-worktree` says of a session it found no tree to delete.
fn no_tree_note(id: &str, in_place: bool) -> String {
    match in_place {
        true => format!("{id} works in its machine's checkout, which goes with the machine — no worktree to delete."),
        false => format!("{id} has no worktree of its own, so there was none to delete."),
    }
}

/// `dray session detach`: the sidebar's Detach from parent, so a bot can hand
/// a hidden task to the reader. Refused where it would change nothing, since
/// a caller detaching a top-level session has the wrong id.
async fn detach_session(id: &str, app: &Sink) -> Result<Response> {
    let item = store::get_session_index_item(id).await?.with_context(|| format!("no session {id}"))?;
    if item.parent_session_id.is_none() && item.adopted_by.is_none() && !item.hidden {
        bail!("session {id} has no parent to detach from");
    }
    store::detach_session(id).await?.with_context(|| format!("no session {id}"))?;
    announce_change(&[id.to_string()], app).await;
    answer_session(id).await
}

/// Where [`attach_to_bot`] left the task: its row, where it runs here, or the
/// answer of the machine it runs on, which announced the change itself.
pub enum Attached {
    Here(SessionIndexItem),
    There(SessionSummary),
}

/// Hands session `id` to the bot `bot` names (#1395), detach's reverse: it
/// becomes that bot's task, hidden under its chat, reporting after each turn.
/// The sidebar's Attach to bot, `dray session attach` and the iOS menu all
/// come here, on the bot's machine. A task on another machine is handed over
/// there and tracked from here, as a `--machine` create's is: its reports wait
/// on its own server for this one to collect, since that machine rarely holds
/// a way back.
pub async fn attach_to_bot(id: &str, bot: &str, app: &Sink) -> Result<Attached> {
    let bot = bots::find_bot(bot).await.map_err(|e| {
        anyhow::anyhow!("{e:#} (a task attaches to a bot on the machine you ask; `dray --machine <name> session attach` asks another)")
    })?;
    let Some(item) = store::get_session_index_item(id).await? else {
        return attach_from_afar(id, &bot).await.map(Attached::There);
    };
    if bots::bot_holding(&item.cwd).await.is_some() {
        bail!("session {id} is a bot's own chat, not a task");
    }
    if bots::in_bot_tree(&item).await {
        bail!("session {id} is already a bot's task — detach it first");
    }
    if item.archived {
        bail!("session {id} is settled — unsettle it first");
    }
    let chat = bots::chat_of(&bot)
        .await
        .with_context(|| format!("{} has no chat yet. Write to it once, then attach the task.", bot.name))?;
    let working = manager().turn_in_flight(id).await;
    let changed = store::attach_session(id, &chat.session_id).await?.with_context(|| format!("no session {id}"))?;
    announce_change(&changed, app).await;
    tell_running_child(id, &bot.name).await;
    let prompt = attach_brief(&item, working).await?;
    let send = SendMessage { session_id: chat.session_id, prompt, from_session_id: Some(id.to_string()) };
    // The task is the bot's whether or not this lands; a failed note costs
    // the bot its briefing, never the attach.
    if let Err(e) = send_message(send, None, app).await {
        eprintln!("[attach] could not brief {} on {id}: {e:#}", bot.name);
    }
    let item = store::get_session_index_item(id).await?.with_context(|| format!("no session {id}"))?;
    Ok(Attached::Here(item))
}

/// [`attach_to_bot`] for a task this index does not hold: the machine holding
/// it hangs it under `bot`'s chat and keeps its reports, and this server
/// collects them. Found the way any verb's session is, so the task's machine
/// must be one this server reaches.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn attach_from_afar(id: &str, bot: &bots::Bot) -> Result<SessionSummary> {
    if crate::remote_reports::machine_of(id).await.is_some() {
        bail!("session {id} is already a bot's task — detach it first");
    }
    let chat = bots::chat_of(bot)
        .await
        .with_context(|| format!("{} has no chat yet. Write to it once, then attach the task.", bot.name))?;
    let machine = match elsewhere::locate(id).await {
        elsewhere::Located::On(machine) => machine,
        elsewhere::Located::Missing(unasked) if !unasked.is_empty() => {
            bail!("no session {id}{}", elsewhere::unasked_note(&unasked))
        }
        elsewhere::Located::Missing(_) => bail!(
            "no session {id} on {}'s machine or any machine it reaches. A bot collects its tasks' reports itself, so add the task's machine to the bot's with `dray machine add`",
            bot.name
        ),
    };
    let saved = crate::machines::on(&machine).await.map_err(anyhow::Error::msg)?;
    let attach = AttachSession { session_id: id.to_string(), bot: bot.name.clone() };
    let mut forward = elsewhere::prepare(Request::AttachSession(attach)).await?;
    // What a forwarded create carries, read the same way there: the chat the
    // task now reports to, which that machine holds no row for.
    forward.caller = Some(Caller { session: chat.clone(), depth: 0, bot_tree: true });
    let session = match elsewhere::forward(&machine, &forward).await? {
        Response::Session { session, .. } => session,
        Response::Error { message } => bail!(message),
        other => bail!("{} answered the attach with {other:?}", saved.name),
    };
    crate::remote_reports::track(&saved.id, id, &chat.session_id).await?;
    Ok(session)
}

#[cfg(not(any(feature = "serve", feature = "desktop")))]
async fn attach_from_afar(id: &str, _bot: &bots::Bot) -> Result<SessionSummary> {
    bail!("no session {id}")
}

/// The far half of [`attach_from_afar`], on the task's own machine: `chat` is
/// the bot's chat on the machine that asked, which collects what this one
/// keeps for it. Refused where a local attach would be.
async fn attach_for_bot_elsewhere(id: &str, bot_name: &str, chat: &SessionIndexItem, app: &Sink) -> Result<Response> {
    let item = store::get_session_index_item(id).await?.with_context(|| format!("no session {id}"))?;
    if bots::bot_holding(&item.cwd).await.is_some() {
        bail!("session {id} is a bot's own chat, not a task");
    }
    // A task already reporting to a bot elsewhere is handed back as asked:
    // the bot's server lost track of it (#2278), and a detach first would
    // throw away the reports it kept meanwhile. A bot's task here, or a
    // sub-task of a far one, still refuses.
    let owed = crate::remote_reports::owed(id).await;
    if bots::bot_chat_of(&item).await.is_some() || (!owed && bots::in_bot_tree(&item).await) {
        bail!("session {id} is already a bot's task — detach it first");
    }
    if item.archived {
        bail!("session {id} is settled — unsettle it first");
    }
    let working = manager().turn_in_flight(id).await;
    // Before the row moves, so a child spawned from here on reads the task
    // prompt that says its replies are relayed.
    crate::remote_reports::owe(id).await?;
    let changed = match store::attach_session(id, &chat.session_id).await {
        Ok(Some(changed)) => changed,
        failed => {
            crate::remote_reports::disown(id).await.ok();
            failed?;
            bail!("no session {id}");
        }
    };
    announce_change(&changed, app).await;
    tell_running_child(id, bot_name).await;
    // Kept as a stall nudge for a task here is: the bot's server delivers it
    // as a message from the task, which is how a local attach briefs the bot.
    let brief = attach_brief(&item, working).await?;
    if let Err(e) = crate::remote_reports::keep(id, &chat.session_id, &item.title, brief).await {
        eprintln!("[attach] could not keep the briefing for {bot_name} on {id}: {e:#}");
    }
    answer_session(id).await
}

/// A running child read its system prompt with no bot to report to; a later
/// spawn reads it with one (`bots::system_prompt`).
async fn tell_running_child(id: &str, bot_name: &str) {
    if manager().has_child(id).await {
        bots::lead_in(
            id,
            format!(
                "[Dray: the user handed this session to the bot \"{}\". Dray now sends your final message of each turn to it automatically, so end each turn with what it needs to know, and don't send that message yourself. It may message you with `dray session send`.]\n\n",
                bot_name.replace(['\n', '\r', ']', '"'], " ")
            ),
        );
    }
}

/// What a bot is told of a task handed to it: where it runs, whether it is
/// working, and its last words. `item` is the row from before the attach.
async fn attach_brief(item: &SessionIndexItem, working: bool) -> Result<String> {
    let place = match item.branch.as_deref() {
        Some(branch) => format!("{} on branch {branch}", item.project_path),
        None => item.project_path.clone(),
    };
    let state = if working {
        "It is working on a turn now; its report comes when that turn ends.".to_string()
    } else {
        format!("It is idle, last active {} ago.", idle_since(&item.modified))
    };
    Ok(format!(
        "Attached: the user handed you this task, started outside your chat. It is yours now like a task you started: its reports come to you after every turn, and you can message, settle and stop it. It runs in {place}. {state} Its last message:\n\n{}",
        last_message_tail(&item.session_id).await?
    ))
}

/// Settles task `id` once the reader merged its PR on `head`, here or on the
/// machine holding it, and deletes its worktree where nothing unsaved is in it.
/// Nobody can be asked from here, so a tree that holds some, or that git cannot
/// read, stays with the settled task. A task moved off `head` holds work
/// the merge did not land and is left be; a task mid-turn is refused by the
/// settle itself. A task whose machine does not answer is left for the bot,
/// since its branch cannot be read.
pub async fn settle_merged(id: &str, head: &str, app: &Sink) -> Result<()> {
    let (row, machine) = match store::get_session_index_item(id).await? {
        Some(row) => (row, None),
        #[cfg(any(feature = "serve", feature = "desktop"))]
        None => match elsewhere::session_row(id).await {
            Some(((machine, _), row)) => (row, Some(machine)),
            None => {
                // A bot's task whose machine is down, merged from its card: the
                // settle waits there for the machine to come back (#1178).
                if let Some(machine) = crate::remote_reports::machine_of(id).await {
                    let tree = crate::stalls::last_known(id).await.is_some_and(|i| i.worktree_name.is_some() && !i.worktree_removed);
                    crate::held_flags::hold_settle_on(&machine, id, tree, Some(head), None, None).await?;
                    crate::held_flags::announce(app, Vec::new()).await;
                }
                return Ok(());
            }
        },
        #[cfg(not(any(feature = "serve", feature = "desktop")))]
        None => return Ok(()),
    };
    // The tree's own HEAD over the branch saved at creation: an agent may
    // check out a branch it named, or move on to new work after the PR.
    let observed = match (&machine, row.worktree_removed) {
        (_, true) => None,
        (None, false) => crate::git::current_branch(&row.cwd).await,
        #[cfg(any(feature = "serve", feature = "desktop"))]
        (Some(machine), false) => elsewhere::branch_at(machine, &row.cwd).await,
        #[cfg(not(any(feature = "serve", feature = "desktop")))]
        (Some(_), false) => None,
    };
    let branch = store::session_branch(&row, observed.as_deref());
    if row.archived || branch.as_deref() != Some(head) {
        return Ok(());
    }
    let spare = owns_worktree(&row) && {
        let cost = match &machine {
            None => crate::session::worktree_cost(&row).await.ok(),
            #[cfg(any(feature = "serve", feature = "desktop"))]
            Some(machine) => elsewhere::worktree_cost(machine, id).await,
            #[cfg(not(any(feature = "serve", feature = "desktop")))]
            Some(_) => None,
        };
        cost.is_some_and(|cost| !cost.holds_work())
    };
    let settle = dray_proto::SettleSession {
        session_id: id.to_string(),
        settled: true,
        delete_worktree: spare,
        from_session_id: None,
    };
    let response = match machine {
        None => settle_session(settle, app).await?,
        #[cfg(any(feature = "serve", feature = "desktop"))]
        Some(machine) => on_machine(&machine, Request::SettleSession(settle), app).await?,
        #[cfg(not(any(feature = "serve", feature = "desktop")))]
        Some(_) => unreachable!(),
    };
    // Another machine's refusal comes back as an answer, not an error.
    if let Response::Error { message } = response {
        bail!(message);
    }
    // The reader's merge settled it, so the bot hears of the settle as theirs.
    crate::bots::note_since(&row, "the user settled it".into(), None, app).await;
    Ok(())
}

/// Index entries changed from here, re-read and handed to the sidebar, which
/// otherwise only learns of a change it made itself.
pub(crate) async fn announce_change(ids: &[String], app: &Sink) {
    for id in ids {
        if let Ok(Some(item)) = store::get_session_index_item(id).await {
            app.emit(SESSION_CHANGED, &item).ok();
        }
    }
}

/// `dray session model`: the composer's model picker, from outside it. Only the
/// pick is written, as the picker's is; the session's next send carries it out
/// through `send_msg`, which compares it against what the child runs and
/// applies it in place or respawns. A prompt already queued behind a running
/// turn bypasses that, so [`SessionManager::carry_pick_to_queue`] covers it.
async fn set_model(set: dray_proto::SetModel, app: &Sink) -> Result<Response> {
    let item = store::get_session_index_item(&set.session_id)
        .await?
        .with_context(|| format!("no session {}", set.session_id))?;
    let mut harness = item.harness;
    if !harness.names_a_cli() {
        bail!("this build cannot run that session's agent, {}", harness.label());
    }
    let model = match set.model.as_deref() {
        Some(alias) => {
            let here = resolve_model(Some(alias), None, harness).await;
            let listed = match &here {
                Ok(model) => crate::session::lists_model(harness, model).await,
                Err(_) => false,
            };
            // Another agent's model moves the task there (#1414). pi, grok and
            // fx take any name, so one only another agent lists is that agent's
            // — once this agent has said what it lists: a probe not answered
            // yet lists nothing, and a move would kill the task's dev server
            // over a name it does serve.
            match listed || !lists_models(harness).await {
                true => here?,
                false => match other_agent_model(alias, harness).await {
                    Some((other, model)) => {
                        harness = other;
                        model
                    }
                    None => here?,
                },
            }
        }
        None => item.model.clone(),
    };
    let switching = harness != item.harness;
    let spec = crate::session::model_spec(harness, &model).await?;
    if set.model.is_some() && harness == Harness::Codex && spec.is_none() {
        bail!("{model} is not a Codex model");
    }
    let label = spec.as_ref().map_or_else(|| model.to_string(), |m| m.label.clone());
    // A bare read writes nothing, even where the recorded level is one the
    // model has since dropped: `send_msg` repairs that on its own.
    let asked = set.model.is_some() || set.effort.is_some();
    let effort = match asked {
        true => {
            let requested = resolve_effort(set.effort.as_deref(), None, harness)?;
            // Another agent's ladder means something else by the same names.
            let current = item.effort.filter(|_| !switching);
            effort_for(spec.as_ref(), requested, current, &label, harness)?
        }
        false => item.effort,
    };
    let changed = switching || model != item.model || effort != item.effort;
    let label = match switching {
        true => format!("{label} on {}", harness.label()),
        false => label,
    };
    let item = match switching {
        true => {
            // Fast mode never carries to another agent (`resolve_fast`'s rule),
            // and the stance narrows to one the agent honours.
            let permission_mode = stance_on(harness, item.permission_mode);
            let pick = store::AgentPick { model: model.clone(), effort, permission_mode, fast: false };
            manager().switch_agent(&item.session_id, harness, pick, app).await?
        }
        false => item,
    };
    let item = match changed {
        true => {
            let item = store::set_session_pick(&item.session_id, model, effort)
                .await?
                .with_context(|| format!("no session {}", set.session_id))?;
            app.emit(SESSION_CHANGED, &item).ok();
            app.emit(SESSION_MODEL_CHANGED, &item).ok();
            manager().carry_pick_to_queue(&item, app).await?;
            item
        }
        false => item,
    };
    Ok(Response::Model {
        session: summarize(item),
        model: label,
        effort: effort.map(|e| e.as_arg().to_string()),
        changed,
    })
}

/// The stance `harness` runs when handed `mode`: `stanceFor` in the app's
/// `permission.ts`, whose comments say why each falls where it does. `plan`
/// always narrows, so a task moved by the CLI never comes out freer.
pub(crate) fn stance_on(harness: Harness, mode: ApprovalPolicy) -> ApprovalPolicy {
    use ApprovalPolicy as A;
    match (harness, mode) {
        // pi.rs still runs a `plan` session read-only.
        (Harness::Pi, A::Plan) => A::Plan,
        (Harness::Pi, _) => A::BypassPermissions,
        // omp.rs runs `dontAsk` as `yolo`, which is Bypass.
        (Harness::Omp, A::DontAsk) => A::BypassPermissions,
        (Harness::Codex | Harness::Fx | Harness::Grok, A::Plan) => A::Manual,
        (Harness::Codex | Harness::Fx, A::DontAsk) => A::Auto,
        (Harness::Grok, A::DontAsk) => A::BypassPermissions,
        // opencode.rs runs `dontAsk` as Auto; Plan is the `plan` agent.
        (Harness::OpenCode, A::DontAsk) => A::Auto,
        // antigravity.rs runs `dontAsk` as Auto; Plan is agy's `plan` mode.
        (Harness::Antigravity, A::DontAsk) => A::Auto,
        // An added agent keeps a stance its modes honour, else falls to Ask.
        (Harness::Acp(id), _) => {
            let honoured = crate::harness::acp_agent::options::known(id)
                .map(|o| crate::harness::acp_agent::options::stances(&o))
                .unwrap_or_else(|| vec![A::Manual, A::BypassPermissions]);
            if honoured.contains(&mode) { mode } else { A::Manual }
        }
        _ => mode,
    }
}

/// Whether `harness` has said which models it serves: Claude Code's are a
/// table, the rest a probe that lists nothing until it answers.
async fn lists_models(harness: Harness) -> bool {
    use crate::harness::{antigravity, codex, fx, grok, omp, opencode, pi};
    match harness {
        Harness::Pi => !pi::models::list().await.is_empty(),
        Harness::Omp => !omp::models::list().await.is_empty(),
        Harness::Fx => !fx::models::list().await.is_empty(),
        Harness::Grok => !grok::models::list().await.is_empty(),
        Harness::OpenCode => !opencode::models::list().await.is_empty(),
        Harness::Antigravity => !antigravity::models::list().await.is_empty(),
        Harness::Codex => !codex::models::list().await.is_empty(),
        _ => true,
    }
}

/// The first other installed agent whose list holds `alias`, with its model.
async fn other_agent_model(alias: &str, current: Harness) -> Option<(Harness, ModelId)> {
    for harness in Harness::ALL.into_iter().filter(|h| *h != current) {
        let Ok(model) = resolve_model(Some(alias), None, harness).await else { continue };
        let listed = crate::session::lists_model(harness, &model).await;
        if listed && crate::binpath::agent_available(harness).await {
            return Some((harness, model));
        }
    }
    None
}

/// The level a session runs at once `spec` replaces its model. A level the
/// model lacks is refused, not dropped, since the caller asked for it by name;
/// none asked keeps `current` where the model has it, as the picker does
/// mid-session, else takes the model's own default.
fn effort_for(
    spec: Option<&crate::models::Model>,
    requested: Option<Effort>,
    current: Option<Effort>,
    label: &str,
    harness: Harness,
) -> Result<Option<Effort>> {
    Ok(match (spec, requested) {
        (Some(spec), Some(level)) if !spec.efforts.contains(&level) => {
            let ladder: Vec<_> = spec.efforts.iter().map(|e| e.as_arg()).collect();
            match ladder.is_empty() {
                true => bail!("{label} takes no effort level"),
                false => bail!("{label} takes effort {}", ladder.join(", ")),
            }
        }
        (None, Some(_)) => bail!("name a model to set an effort on — {} picks its own here", harness.label()),
        (Some(spec), level) => crate::models::resolve_effort(spec, level.or(current)),
        (None, None) => current,
    })
}

async fn answer_session(id: &str) -> Result<Response> {
    let item = store::get_session_index_item(id).await?.with_context(|| format!("no session {id}"))?;
    Ok(Response::Session { session: summarize(item), note: None })
}

/// One `dray browser` step: CEF's tabs in the Mac app, a headless Chromium
/// in a server or an app built without CEF.
async fn browse(request: dray_proto::BrowserRequest) -> Result<Response> {
    let answered = |answer: Result<_, String>| match answer {
        Ok((output, data)) => Response::Browser { output, data },
        Err(message) => Response::error(message),
    };
    #[cfg(feature = "cef")]
    if !crate::is_server() {
        return Ok(answered(crate::cef::automation::run(&request.session_id, request.action).await));
    }
    Ok(answered(crate::headless::automation::run(&request.session_id, request.action).await))
}

/// Files a video, or for `image` a screenshot, for a session's chat. The folder
/// is worked out here because only the server knows its home, and it is the
/// one the session's delete sweeps.
async fn add_video(request: dray_proto::AddVideo, image: bool) -> Result<Response> {
    let dray_proto::AddVideo { session_id, path, name } = request;
    store::get_session_index_item(&session_id).await?.with_context(|| format!("no session {session_id}"))?;
    let dir = store::get_home_app_dir().await?.join("browser/recordings").join(&session_id);
    let filed = tokio::task::spawn_blocking(move || {
        let source = Path::new(&path);
        // Without this a video handed to `dray image add` would be filed as one.
        if image && !crate::recording::is_image(source) {
            return Err(format!("{path} is not a PNG or JPEG"));
        }
        crate::recording::add(source, &dir, name.as_deref())
    })
    .await?;
    Ok(match filed {
        Ok(path) => Response::Video { path: path.to_string_lossy().into_owned() },
        Err(message) => Response::error(message),
    })
}

/// Posts a merge card for a task's open pull request into the calling chat.
/// The PR is looked up now, so an agent posting too early is told so rather
/// than leaving a card with nothing to merge. Refused while the task is
/// mid-turn, as the automatic card waits then.
async fn post_merge_card(card: dray_proto::MergeCard, app: &Sink) -> Result<Response> {
    let chat = store::get_session_index_item(&card.session_id)
        .await?
        .with_context(|| format!("no session {}", card.session_id))?;
    let task_id = &card.task_session_id;
    let task = CardTask::find(task_id).await?.with_context(|| format!("no session {task_id}"))?;
    let busy = || format!("\"{}\" is still working; its card goes up on its own once its turn ends and the PR is ready", task.row.title);
    anyhow::ensure!(task.row.status != store::SessionStatus::InProgress, busy());
    let branch = task.branch().await.with_context(|| format!("session {task_id} has no branch"))?;
    let (number, url) = task.open_pr(&branch).await?;
    let _held = POSTING_CARD.lock().await;
    // Asked again after the lookups, which take seconds: a prompt sent to the
    // task meanwhile has opened a turn the first look could not see.
    anyhow::ensure!(!task.working().await?, busy());
    let title = task.row.title.clone();
    let payload = task.card(branch, number, url.clone());
    manager().post_event(&card.session_id, chat.harness, payload, app).await?;
    Ok(Response::MergeCard { number, url, title })
}

/// Held over every merge card's post, by hand or automatic, so the automatic
/// one's check of the log and its append cannot straddle another post.
static POSTING_CARD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The task a merge card names: its row, and the machine holding it (id, name)
/// where that is not this one — a bot's task run in a sandbox of its own.
struct CardTask {
    row: SessionIndexItem,
    machine: Option<(String, String)>,
}

impl CardTask {
    /// Here first; a miss asks every machine this server reaches.
    async fn find(id: &str) -> Result<Option<Self>> {
        if let Some(row) = store::get_session_index_item(id).await? {
            return Ok(Some(Self { row, machine: None }));
        }
        #[cfg(any(feature = "serve", feature = "desktop"))]
        if let Some((machine, row)) = elsewhere::session_row(id).await {
            return Ok(Some(Self { row, machine: Some(machine) }));
        }
        Ok(None)
    }

    /// Whether the task is mid-turn now, when no card may go up: it may still
    /// be pushing fixes. Read fresh, never off the row this was found with. A
    /// task here also asks its child, which opens the turn the moment a prompt
    /// is sent, ahead of the row's write.
    async fn working(&self) -> Result<bool> {
        let id = &self.row.session_id;
        if self.machine.is_none() && manager().turn_in_flight(id).await {
            return Ok(true);
        }
        let fresh = Self::find(id).await?;
        Ok(fresh.is_some_and(|t| t.row.status == store::SessionStatus::InProgress))
    }

    /// The frontend's `sessionBranch`: git's own HEAD while a tree here exists,
    /// since an agent may have checked out a branch it named itself.
    async fn branch(&self) -> Option<String> {
        let row = &self.row;
        let observed = match self.machine.is_none() && !row.worktree_removed {
            true => crate::git::current_branch(&row.cwd).await,
            false => None,
        };
        store::session_branch(row, observed.as_deref())
    }

    /// The open pull request on `branch`, read where the task's checkout is.
    async fn open_pr(&self, branch: &str) -> Result<(u64, String)> {
        let open = match &self.machine {
            None => crate::github::prs_for_branch(self.row.project_path.clone(), branch.to_string())
                .await
                .map_err(|e| anyhow::anyhow!("could not read pull requests: {e:?}"))?
                .into_iter()
                .find(|pr| pr.state == "OPEN")
                .map(|pr| (pr.number, pr.url)),
            #[cfg(any(feature = "serve", feature = "desktop"))]
            Some((id, _)) => elsewhere::open_pr(id, &self.row.project_path, branch).await?,
            #[cfg(not(any(feature = "serve", feature = "desktop")))]
            Some(_) => None,
        };
        open.with_context(|| format!("no open pull request on {branch}; open one first"))
    }

    fn card(self, branch: String, number: u64, url: String) -> crate::events::AgentEventPayload {
        let repo = self.machine.as_ref().and_then(|_| crate::github::slug_from_pr_url(&url));
        crate::events::AgentEventPayload::MergeCard {
            task_id: self.row.session_id,
            title: self.row.title,
            project_path: self.row.project_path,
            branch,
            number,
            url,
            machine: self.machine.map(|(_, name)| name),
            repo,
        }
    }
}

/// The chat a merge card goes in for a task `parent` started, as its sessions
/// oldest first: the card is posted in the last, and a card in any of them
/// counts. A normal task's is `parent` itself. A bot's task goes to the bot's
/// chat, since Start fresh settles the session that started it, and an agent
/// switch leaves earlier sessions on screen in the same conversation. A bot's
/// sub-task goes to the task that started it, or once that is settled, the
/// nearest live session above it. Empty where there is none.
async fn card_chat(parent: SessionIndexItem) -> Result<Vec<SessionIndexItem>> {
    let parent = match parent.archived && bots::keeps_children(&parent).await {
        true => match store::live_from(&parent).await? {
            Some(live) => live,
            None => return Ok(Vec::new()),
        },
        false => parent,
    };
    Ok(match bots::bot_at(&parent.cwd).await {
        Some(bot) => bots::chat_sessions(&bot.path).await?,
        None if parent.archived => Vec::new(),
        None => vec![parent],
    })
}

/// Posts a merge card for task `task_id`'s pull request in the chat that its
/// parent `session_id` belongs to, once the app judges the PR ready, unless
/// that chat already holds a card for it — one the agent posted by hand
/// counts. Answers the chat the card is in, or `None` where there is no chat
/// to post in yet or the task is mid-turn, which the caller asks again about.
///
/// Called on the parent's server, so a task on another machine finds its chat
/// here; the task itself is looked up here or on the machines this server
/// reaches. The PR comes from the app's own marks read, so no `gh` runs. The
/// log is the record of what was posted, so a restart or a second client
/// never posts twice.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn auto_merge_card(
    session_id: String,
    task_id: String,
    number: u64,
    url: String,
    branch: String,
    sink: Sink,
) -> Result<Option<String>, crate::Fail> {
    let _held = POSTING_CARD.lock().await;

    // A deleted parent is bridged by the task's adoption, as its reports are.
    let adopted_by = match store::get_session_index_item(&task_id).await? {
        Some(task) => task.adopted_by,
        None => None,
    };
    let mut parent = store::get_session_index_item(&session_id).await?;
    if let (None, Some(by)) = (&parent, adopted_by) {
        parent = store::get_session_index_item(&by).await?;
    }
    let Some(parent) = parent else {
        return Ok(None);
    };
    let sessions = card_chat(parent).await?;
    let Some(chat) = sessions.last() else {
        return Ok(None);
    };
    let needle = serde_json::to_string(&url).unwrap_or_default();
    for session in &sessions {
        let posted = |e: &crate::events::AgentEvent| {
            matches!(&e.payload, crate::events::AgentEventPayload::MergeCard { url: u, .. } if *u == url)
        };
        if store::log_holds(&session.session_id, needle.as_bytes(), posted).await? {
            return Ok(Some(chat.session_id.clone()));
        }
    }
    let Some(task) = CardTask::find(&task_id).await? else {
        return Ok(None);
    };
    // A task gone mid-turn since the app's look is asked again later.
    if task.row.archived || task.working().await? {
        return Ok(None);
    }
    manager().post_event(&chat.session_id, chat.harness, task.card(branch, number, url), &sink).await?;
    Ok(Some(chat.session_id.clone()))
}

/// Tags a session that already exists, or untags it.
///
/// **Written down as given, with nothing asked of the tracker.** A link is a
/// local record — this session is about that work — so making it depend on a
/// reachable Linear and a stored key meant it could fail for reasons that have
/// nothing to do with what it records. The caller is an agent that has just
/// read the issue through the tracker's own MCP server and holds the title and
/// the URL already; asking a second system for what the caller has in hand is a
/// round trip whose only contribution is a way to fail.
///
/// Every issue is applied in turn and the *whole* resulting list comes back, so
/// a caller sees what the session carries rather than a diff it has to apply to
/// what it believed. One that fails stops the run: a partial tagging reported
/// as a success is the shape of failure this protocol exists to avoid, and the
/// ones already applied are on the session the answer names.
async fn link_issues(link: LinkIssues, app: &Sink) -> Result<Response> {
    if link.issues.is_empty() {
        bail!("name at least one issue, like DRA-53");
    }

    // An unknown session is answered before anything is written, so a typo in
    // the id cannot half-apply a list.
    store::get_session_index_item(&link.session_id)
        .await?
        .with_context(|| format!("no session {}", link.session_id))?;

    let mut linked = Vec::new();
    let mut applied = 0usize;
    let mut failure = None;
    for input in &link.issues {
        match apply_issue(&link, input).await {
            Ok(list) => {
                linked = list;
                applied += 1;
            }
            Err(e) => {
                failure = Some(e);
                break;
            }
        }
    }

    // Announced before the failure is returned, since each issue is its own
    // index write: one that landed is on the session whatever the next one
    // did, and leaving it unannounced is the very staleness this event exists
    // to remove. `linked` is the whole list as of the last write that worked,
    // so it needs no assembling — but it is only *news* if something wrote,
    // and an empty list is real news when the last link was the one removed.
    if applied > 0 {
        app.emit(
            ISSUES_CHANGED,
            &IssuesChangedEvent { session_id: link.session_id.clone(), issues: linked.clone() },
        )
        .ok();
    }

    if let Some(e) = failure {
        return Err(e);
    }

    Ok(Response::Linked {
        issues: linked
            .into_iter()
            .map(|issue| IssueLink {
                identifier: issue.identifier,
                title: issue.title,
                url: issue.url,
            })
            .collect(),
    })
}

/// One issue applied to one session, answering the session's whole list.
///
/// Split out of [`link_issues`] so the loop there can keep hold of a failure
/// instead of returning through it — the writes before it have already landed.
async fn apply_issue(link: &LinkIssues, input: &IssueInput) -> Result<Vec<IssueRef>> {
    let identifier = issues::address(&input.identifier)
        .await
        .with_context(|| format!("{} is not an issue identifier", input.identifier))?;

    if link.unlink {
        store::unlink_session_issue(&link.session_id, &identifier).await
    } else {
        store::link_session_issue(
            &link.session_id,
            IssueRef {
                // By shape: `dray issue link` asks the tracker nothing, so
                // the identifier is the only thing that can say which one
                // this belongs to — `owner/repo#12` is GitHub's.
                tracker: IssueTracker::of(&identifier),
                // No tracker call, so no stable tracker id to record. The
                // identifier stands in: `unlink_session_issue` already
                // matches on either, so a link made here is removable by
                // the panel's button and by `dray issue unlink` alike.
                id: identifier.clone(),
                identifier,
                title: input.title.clone().unwrap_or_default(),
                url: input.url.clone().unwrap_or_default(),
            },
        )
        .await
    }
}

/// `--size` on a task this machine runs itself, which has no size to pick.
const SIZE_NEEDS_MACHINE: &str = "--size names a sandbox machine's size — pass --machine boat (or instabox, agent37, e2b, or a plugin's id) with it";

async fn create_session(create: CreateSession, caller: Option<&Caller>, app: &Sink) -> Result<Response> {
    if create.prompt.trim().is_empty() {
        bail!("a session needs a prompt");
    }
    if create.size.is_some() {
        bail!("{SIZE_NEEDS_MACHINE}");
    }

    let calling = calling(create.parent_session_id.as_deref(), caller).await?;
    check_depth(calling.as_ref().map(|c| c.1))?;
    let parent = calling.map(|c| c.0);

    // A hidden session surfaces only as cards beside its parent, so one
    // made from a terminal would be listed nowhere at all.
    if create.hidden && parent.is_none() {
        bail!("--hidden needs a calling session: a hidden session shows only beside its parent");
    }

    let by_bot = under_bot(parent.as_ref(), caller).await;
    let hidden = create.hidden || by_bot;

    if create.no_project && (create.base.is_some() || create.project_path.is_some()) {
        bail!("--no-project runs in a scratch folder, so it takes no --project or --base");
    }
    // The scratch folder is made only after every check that can refuse, so
    // a refused create leaves no empty folder behind.
    let project_path = match create.no_project {
        true => String::new(),
        false => resolve_project(&create, parent.as_ref())?,
    };
    if !create.no_project {
        refuse_bot_folder(&project_path).await?;
    }
    if create.no_worktree && create.base.is_some() {
        bail!("--base starts a worktree, so it cannot go with --no-worktree");
    }
    // Refused here rather than left to the harness, which would fail after the
    // row is written and leave a task that can never start.
    if !create.no_worktree && !create.no_project && !crate::git::is_repo(&project_path).await {
        bail!("{project_path} is no git repository — pass --no-worktree to run in it as it is");
    }

    // The project is deliberately *not* attached here. The sidebar's filter
    // defaults to null and lists every session whatever its project, so a
    // session under an unattached repo is already reachable — while
    // `add_project` bumps `last_selected` and resorts the list, which would
    // let an agent's call quietly reorder the user's project picker.
    let added = added_agent_ids().await;
    let harness = resolve_harness(create.harness.as_deref(), parent.as_ref(), &added)?;
    let model = resolve_model(create.model.as_deref(), parent.as_ref(), harness).await?;

    let effort = resolve_effort(create.effort.as_deref(), parent.as_ref(), harness)?;
    let (permission_mode, lowered) =
        resolve_stance(create.permission_mode.as_deref(), parent.as_ref(), by_bot, harness)?;
    let fast = resolve_fast(create.fast, parent.as_ref(), harness);

    // Resolved before anything is written, so a `--base` naming a session or a
    // ref that cannot be found costs an error rather than a session sitting in
    // the sidebar on the wrong base.
    let base = match create.base.as_deref() {
        Some(from) => Some(resolve_base(from, &project_path).await?),
        None => None,
    };

    // A bot's task landing where another bot already works: said, never refused.
    let warning = match parent.as_ref().filter(|_| !create.no_project) {
        Some(parent) => match bots::bot_chat_of(parent).await {
            Some(chat) => match bots::bot_at(&chat.cwd).await {
                Some(own) => bots::overlap(&project_path, &own).await,
                None => None,
            },
            None => None,
        },
        None => None,
    };
    let warning = match (lowered, warning) {
        (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
        (a, b) => a.or(b),
    };

    let project_path = match create.no_project {
        true => crate::scratch::new_dir(&create.prompt).await?,
        false => project_path,
    };

    let session_id = uuid::Uuid::now_v7().to_string();
    // Before the spawn, which reads it for the task's own prompt.
    if caller.is_some_and(|c| c.bot_tree) {
        crate::remote_reports::owe(&session_id).await?;
    }
    let manager = manager();

    let outcome = manager
        .send_msg(
            &session_id,
            &create.prompt,
            &[],
            &create.issues,
            harness,
            model,
            effort,
            permission_mode,
            fast,
            &project_path,
            None,
            // On unless the caller opts out. Sessions created this way run at
            // the same time, and several agents writing to one checkout
            // overwrite each other, so `--no-worktree` is for work that
            // changes no repo: setting up a machine, research, infra.
            !create.no_worktree && !create.no_project,
            // Never named by the caller: an agent has no basis for choosing
            // one, and a name that collides is a create that fails for a field
            // nobody wanted. `None` lets the app generate a readable one.
            None,
            base.as_ref(),
            true,
            create.parent_session_id.as_deref(),
            hidden,
            create.title.as_deref(),
            // The creating session is this one's *parent*, which the sidebar
            // already draws by nesting the row. Its opening prompt is the brief,
            // not a message relayed into a conversation already under way.
            None,
            None,
            None,
            app,
        )
        .await?;

    let item = outcome
        .snapshot
        .map(|s| s.index_item)
        .context("the session was created but returned no index entry")?;

    // After the send, so the row the sidebar gains is one that actually started.
    app.emit(SESSION_CREATED, &item).ok();

    Ok(Response::Created {
        session: summarize(item),
        base_ref: base.map(|b| b.name().to_string()),
        warning,
    })
}

/// Saves a task for later with the picks `dray new` would have given it, and
/// always with a worktree: an agent that leaves work for the reader has no
/// standing to put it in the reader's own checkout.
async fn create_draft(create: CreateDraft, caller: Option<&Caller>, app: &Sink) -> Result<Response> {
    if create.prompt.trim().is_empty() {
        bail!("a draft needs a prompt");
    }
    let parent = calling(create.parent_session_id.as_deref(), caller).await?.map(|c| c.0);
    let project_path = project_from(create.project_path.as_deref(), parent.as_ref())
        .context("no project — run this inside a git repo or pass --project")?;
    refuse_bot_folder(&project_path).await?;
    let added = added_agent_ids().await;
    let harness = resolve_harness(create.harness.as_deref(), parent.as_ref(), &added)?;
    // Checked now so a typo fails here rather than when the reader starts it;
    // stored as written, and resolved again at the start.
    if let Some(base) = create.base.as_deref() {
        resolve_base(base, &project_path).await?;
    }
    let (permission_mode, warning) = resolve_stance(
        create.permission_mode.as_deref(),
        parent.as_ref(),
        under_bot(parent.as_ref(), caller).await,
        harness,
    )?;
    let draft = StoredDraft {
        id: uuid::Uuid::now_v7().to_string(),
        prompt: create.prompt,
        project_path,
        harness,
        model: resolve_model(create.model.as_deref(), parent.as_ref(), harness).await?,
        effort: resolve_effort(create.effort.as_deref(), parent.as_ref(), harness)?,
        permission_mode,
        fast: resolve_fast(create.fast, parent.as_ref(), harness),
        use_worktree: true,
        base: create.base,
        created: crate::events::now_rfc3339(),
    };
    drafts::save_draft(serde_json::to_value(&draft)?).await?;
    app.emit(DRAFTS_CHANGED, ()).ok();
    Ok(Response::Draft { draft: summarize_draft(draft), warning })
}

/// Every draft `start` can start, newest first, or those of the project
/// `--project` names.
async fn list_drafts(list: ListSessions) -> Result<Response> {
    let scope = draft_scope_here(&list).await;
    let mut drafts: Vec<_> = drafts::stored()
        .await?
        .into_iter()
        .filter(|d| scope.as_deref().is_none_or(|p| d.project_path == p))
        .collect();
    drafts.sort_by(|a, b| b.created.cmp(&a.created));
    Ok(Response::Drafts { drafts: drafts.into_iter().map(summarize_draft).collect() })
}

/// [`draft_scope`] against this server's bots.
async fn draft_scope_here(list: &ListSessions) -> Option<String> {
    let bots = crate::bots::bots_here().await;
    draft_scope(list, &bots.iter().map(|b| b.path.as_str()).collect::<Vec<_>>())
}

/// The project a draft listing is narrowed to, or `None` for every draft.
///
/// Only a path the caller named narrows it, never the calling session's
/// project: drafts are one list in the sidebar, and `start` takes any of them.
/// Scoped by caller, a bot's chat listed only its own folder, which holds no
/// drafts, and answered "No drafts." over a full file. A CLI from before that
/// sends the folder it ran in as the path, so a bot's folder is no scope either.
fn draft_scope(list: &ListSessions, bot_folders: &[&str]) -> Option<String> {
    if list.all {
        return None;
    }
    let scope = project_from(list.project_path.as_deref(), None)?;
    (!bot_folders.iter().any(|bot| crate::bots::holds(bot, &scope))).then_some(scope)
}

/// The project a listing is narrowed to, or `None` for `--all`.
async fn scope_of(list: &ListSessions) -> Result<Option<String>> {
    if list.all {
        return Ok(None);
    }
    let parent = parent_of(list.parent_session_id.as_deref()).await?;
    Ok(project_from(list.project_path.as_deref(), parent.as_ref()))
}

/// Read before it is taken, so a draft this build cannot spell is refused
/// rather than deleted unseen.
async fn remove_draft(id: &str, app: &Sink) -> Result<Response> {
    let draft = find_draft(id).await?;
    drafts::delete_draft(id.to_owned()).await.map_err(|e| e.0)?;
    app.emit(DRAFTS_CHANGED, ()).ok();
    Ok(Response::Draft { draft: summarize_draft(draft), warning: None })
}

async fn find_draft(id: &str) -> Result<StoredDraft> {
    drafts::stored()
        .await?
        .into_iter()
        .find(|d| d.id == id)
        .with_context(|| format!("no draft {id}"))
}

/// Starts a draft as a session nested under the caller. The draft is taken off
/// the list first, so two starts racing make one session, and put back if the
/// start fails.
///
/// The worktree is the draft's own pick: off only where a person saved it so in
/// the app, which is the one way an agent can start work in the main checkout.
async fn start_draft(start: StartDraft, caller: Option<&Caller>, app: &Sink) -> Result<Response> {
    let draft = find_draft(&start.id).await?;
    let calling = calling(start.parent_session_id.as_deref(), caller).await?;
    check_depth(calling.as_ref().map(|c| c.1))?;
    let hidden = under_bot(calling.as_ref().map(|c| &c.0), caller).await;
    let held = drafts::take(&draft.id)
        .await?
        .with_context(|| format!("no draft {}", draft.id))?;
    app.emit(DRAFTS_CHANGED, ()).ok();
    let owes = caller.is_some_and(|c| c.bot_tree);
    let started = start_session(&draft, start.parent_session_id.as_deref(), hidden, owes, app).await;
    let Err(error) = started else {
        if let Err(e) = drafts::started(&draft.id).await {
            eprintln!("[draft remove err] {e:#}");
        }
        return started;
    };
    // The prompt rides the error where the draft cannot go back, so the task
    // survives in the caller's output even with the file unwritable.
    if let Err(lost) = drafts::restore(held).await {
        bail!(
            "{error:#}, and the draft could not be put back ({lost:#}). It read:\n{}",
            draft.prompt
        );
    }
    app.emit(DRAFTS_CHANGED, ()).ok();
    Err(error)
}

/// Starts `draft` as a session. A start that fails leaves no row: the draft goes
/// back on the list, and starting it again would list the task twice.
async fn start_session(
    draft: &StoredDraft,
    parent: Option<&str>,
    hidden: bool,
    owes_reports: bool,
    app: &Sink,
) -> Result<Response> {
    // Read again at the start rather than trusted from the save: the branch a
    // session id names, or the ref itself, may have moved or gone since.
    let no_project = draft.project_path == crate::scratch::PICK;
    // Saved on a machine without the project: cloned first, as the app's send does.
    let cloned = match no_project {
        true => None,
        false => crate::projects::clone_attach_pick(&draft.project_path, app.clone()).await?,
    };
    let project = cloned.as_deref().unwrap_or(&draft.project_path);
    let base = match draft.base.as_deref() {
        Some(base) => Some(resolve_base(base, project).await?),
        None => None,
    };
    let cwd = match no_project {
        true => crate::scratch::new_dir(&draft.prompt).await?,
        false => project.to_string(),
    };
    let session_id = uuid::Uuid::now_v7().to_string();
    // Before the spawn, as `create_session` does: a bot's task from another
    // machine is told at spawn that its replies are relayed.
    if owes_reports {
        crate::remote_reports::owe(&session_id).await?;
    }
    let outcome = manager()
        .send_msg(
            &session_id,
            &draft.prompt,
            &[],
            &[],
            draft.harness,
            draft.model.clone(),
            draft.effort,
            draft.permission_mode,
            draft.fast,
            &cwd,
            None,
            draft.use_worktree && !no_project,
            None,
            base.as_ref(),
            true,
            parent,
            hidden,
            None,
            None,
            None,
            None,
            app,
        )
        .await;
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            if manager().undo_start(&session_id).await {
                app.emit(SESSION_DELETED, &SessionDeletedEvent { session_id }).ok();
            }
            return Err(error);
        }
    };
    let item = outcome
        .snapshot
        .map(|s| s.index_item)
        .context("the session was created but returned no index entry")?;

    app.emit(SESSION_CREATED, &item).ok();
    Ok(Response::Created { session: summarize(item), base_ref: base.map(|b| b.name().to_string()), warning: None })
}

/// What `--base` starts the new worktree at: a session id, a branch, or any
/// other ref.
///
/// A session id is tried first, because it is the address everywhere else in
/// `dray` — `ls` prints it, `send` takes it — and an agent holding one should
/// not have to learn how Dray names branches to point at that session's work.
/// A ref that happens to look like a session id is the only ambiguity, and a
/// v7 UUID is not a branch name anybody types. A session's work is forked onto
/// a branch of the new tree's own, so a reviewer never commits onto it.
///
/// A branch — here, or only on the remote — is worked on by its own name, by
/// the same rules as the new-task composer's branch picker
/// ([`crate::git::create_worktree_from_branch`]). Any other ref is forked,
/// `origin/<branch>` fetched first so one this clone never saw still starts.
///
/// The session's branch comes from [`store::session_branch`], the one reading
/// of that question, so this cannot start a reviewer on one branch while the
/// author's header names another.
///
/// **Committed work only**, and nothing here can change that: a worktree at a
/// branch tip carries what was committed and not what the author has open in
/// their editor. Usually right for a review, and said plainly in the skill,
/// because the failure is an agent reporting confidently on a tree that is
/// missing the very change the user is looking at.
pub(crate) async fn resolve_base(from: &str, project_path: &str) -> Result<Base> {
    if let Some(item) = store::get_session_index_item(from).await? {
        // A session in a detached tree has its work on that tree's HEAD, ahead
        // of the branch it pushes to.
        if item.worktree_name.is_some() && !item.worktree_removed && crate::git::current_branch(&item.cwd).await.is_none() {
            if let Some(head) = crate::git::resolve_commit(&item.cwd, "HEAD").await {
                return Ok(Base::Fork(head));
            }
        }
        // Read where the session actually runs, which is its worktree for a
        // worktree session — `session_branch` outranks it for a relocated one,
        // whose `cwd` is the shared project root.
        // The tree's own branch, where its work is, over a record naming the
        // branch its PR came from, which may exist on `origin` alone.
        let observed = crate::git::current_branch(&item.cwd).await.filter(|_| !item.worktree_removed);
        let branch = observed.or_else(|| store::session_branch(&item, None)).with_context(|| {
            format!(
                "session {from} is on no branch — a detached HEAD, or a directory that is not \
                 a repository. Pass a branch or a commit instead."
            )
        })?;

        // A session in another repo — or one whose branch has since been
        // deleted — names a branch this one has never heard of. Said here
        // rather than left to git, whose error names the branch without saying
        // that a session was what asked for it.
        if crate::git::resolve_commit(project_path, &branch).await.is_none() {
            bail!(
                "session {from} is on branch {branch}, which {project_path} does not have — \
                 check the two are the same repository, and that the branch still exists"
            );
        }

        return Ok(Base::Fork(branch));
    }

    if crate::git::is_branch(project_path, from).await {
        return Ok(Base::Branch(from.to_string()));
    }
    if crate::git::fetch_remote_branch(project_path, from).await {
        return Ok(Base::Fork(from.to_string()));
    }
    if crate::git::resolve_commit(project_path, from).await.is_some() {
        return Ok(Base::Fork(from.to_string()));
    }

    bail!("{from} is neither a session id nor a branch, tag or commit in {project_path} or on its remote")
}

async fn list_sessions(list: ListSessions) -> Result<Response> {
    let items = store::list_session_index_items(false).await?;

    let scope = if list.all {
        None
    } else {
        let parent = match list.parent_session_id.as_deref() {
            Some(id) => store::get_session_index_item(id).await?,
            None => None,
        };
        project_from(list.project_path.as_deref(), parent.as_ref())
    };

    let sessions = items
        .into_iter()
        .filter(|i| scope.as_deref().is_none_or(|p| i.project_path == p))
        .map(summarize)
        .collect();

    Ok(Response::Listed { sessions, unanswered: Vec::new() })
}

/// Refuses a create from a caller already [`MAX_DEPTH`] deep.
fn check_depth(depth: Option<usize>) -> Result<()> {
    let Some(depth) = depth else { return Ok(()) };
    if depth >= MAX_DEPTH {
        bail!(
            "this session is {depth} levels deep already — a spawned session may create \
             sessions, but those may not create more. Ask the user to start the next \
             batch from a top-level session."
        );
    }
    Ok(())
}

/// How many creates deep this session already sits, up to [`MAX_DEPTH`]. A
/// session with no parent is depth 0, one created by an agent is depth 1.
///
/// The walk stops at the cap rather than counting on: anything past it is
/// refused whatever the number, and stopping is what keeps an index that
/// somehow points at itself from hanging the caller's turn.
async fn depth_of(item: &SessionIndexItem) -> Result<usize> {
    let mut depth = 0;
    let mut cursor = item.parent_session_id.clone();

    while let Some(id) = cursor {
        depth += 1;
        if depth >= MAX_DEPTH {
            break;
        }
        cursor = store::get_session_index_item(&id)
            .await?
            .and_then(|parent| parent.parent_session_id);
    }

    Ok(depth)
}

/// The caller's alias if it gave one, else the parent's recorded model, else
/// the harness's default. A parent indexed before models were recorded reads
/// back as `Unknown`, which has no CLI alias — so that falls through to the
/// default rather than failing a create for a field the user never chose.
///
/// Inheritance is filtered by harness, not just by "is this a model we know":
/// a Codex session spawned from a Claude one would otherwise inherit `opus`,
/// which Codex cannot run at all, and the create would fail at the spawn for a
/// choice nobody made.
///
/// Codex answers both halves itself, since its list is the machine's: an alias
/// it reports resolves even where this build's table has never heard of it, and
/// the default is the list's first row rather than a model named here that the
/// *installed* Codex may not have.
async fn resolve_model(
    requested: Option<&str>,
    parent: Option<&SessionIndexItem>,
    harness: Harness,
) -> Result<ModelId> {
    if let Some(alias) = requested {
        let found = match harness {
            Harness::Codex => crate::harness::codex::models::id_for_arg(alias).await,
            _ => id_for_arg(alias, harness),
        };

        return found.with_context(|| {
            let known: Vec<_> = models_for(harness).into_iter().map(|m| m.arg).collect();
            format!("unknown model {alias:?} — try {}", known.join(", "))
        });
    }

    if let Some(inherited) = parent.map(|p| p.model.clone()).filter(|id| runs_on(id, harness)) {
        return Ok(inherited);
    }

    Ok(match harness {
        Harness::Codex => crate::harness::codex::models::default_model().await,
        // `None` is pi's answer and means "pass no `--model`": pi is
        // multi-provider, so any constant named here might not exist on the
        // machine, and its own settings already say which model the reader
        // wants. The unset sentinel is what carries that through the index.
        _ => default_model_for(harness).unwrap_or_default(),
    })
}

/// The caller's level if it gave one, else the parent's, else `None` — which
/// `send_msg` resolves to the model's own default through
/// [`models::resolve_effort`], the same call that drops an effort a model has
/// no levels for.
///
/// Inheritance is filtered by harness for [`resolve_model`]'s reason, one step
/// further on: the two ladders share their names but not their scale. Codex
/// reasons at every level and starts at Medium, where Claude's models start at
/// High — so a Claude parent's `high` carried onto Codex sets a level nobody
/// picked, and does it silently, since Codex accepts the flag.
fn resolve_effort(
    requested: Option<&str>,
    parent: Option<&SessionIndexItem>,
    harness: Harness,
) -> Result<Option<Effort>> {
    if let Some(alias) = requested {
        return Ok(Some(Effort::from_arg(alias).with_context(|| {
            format!("unknown effort {alias:?} — try low, medium, high, xhigh, max or ultra")
        })?));
    }

    Ok(parent.filter(|p| p.harness == harness).and_then(|p| p.effort))
}

/// The new session's stance, and a note when the flag asked for more than it
/// got: the flag if given, else Auto under a bot, else the parent's. A bot's
/// chat stance is the reader's pick for talking to it, and a Plan or Ask every
/// time chat handing that to every task it starts would leave work stalled
/// where nobody is watching.
///
/// The flag is capped by the caller, or a prompt-injected agent could start a
/// task freer than itself: its own stance, or what it would get unasked where
/// that is looser — a Plan bot's tasks already start on Auto. Only a Bypass
/// caller starts a Bypass task. A terminal call has no caller and no cap.
fn resolve_stance(
    requested: Option<&str>,
    parent: Option<&SessionIndexItem>,
    by_bot: bool,
    harness: Harness,
) -> Result<(ApprovalPolicy, Option<String>)> {
    let unasked = if by_bot {
        ApprovalPolicy::Auto
    } else {
        parent.map_or_else(ApprovalPolicy::default, |p| p.permission_mode)
    };
    let Some(arg) = requested else {
        return Ok((if by_bot { stance_on(harness, unasked) } else { unasked }, None));
    };
    let asked: ApprovalPolicy = serde_json::from_value(serde_json::Value::String(arg.to_string()))
        .ok()
        .with_context(|| format!("unknown permission mode {arg:?} — try auto, manual, plan or bypassPermissions"))?;
    let cap = parent.map(|p| if latitude(p.permission_mode) >= latitude(unasked) { p.permission_mode } else { unasked });
    let (mode, note) = match cap {
        Some(cap) if latitude(asked) > latitude(cap) => (
            cap,
            Some(format!(
                "Asked for {}, got {}: a task cannot run looser than the session that starts it.",
                asked.as_arg(),
                cap.as_arg()
            )),
        ),
        _ => (asked, None),
    };
    Ok((stance_on(harness, mode), note))
}

/// How much a stance lets an agent do unasked, for capping one against another.
/// `dontAsk` sits with Auto, which most harnesses run it as.
fn latitude(mode: ApprovalPolicy) -> u8 {
    match mode {
        ApprovalPolicy::Plan => 0,
        ApprovalPolicy::Manual => 1,
        ApprovalPolicy::Auto | ApprovalPolicy::DontAsk => 2,
        ApprovalPolicy::BypassPermissions => 3,
    }
}

/// The new session's fast mode: the flag if given, else the parent's, else off.
///
/// Inherited **within one harness only**, the boundary `model` and `effort`
/// already stop at. Their reason is that the two ladders share every name while
/// meaning different things; this one's is plainer — a `true` carried from a
/// Claude parent onto a Codex child turns on a paid tier on another vendor's
/// account, which is more than "run this one like me" can be read to ask for.
fn resolve_fast(requested: Option<bool>, parent: Option<&SessionIndexItem>, harness: Harness) -> bool {
    requested.unwrap_or_else(|| parent.is_some_and(|p| p.harness == harness && p.fast))
}

/// Sends a prompt into a session that already exists.
///
/// The target's *own* recorded model, effort and permission mode are passed
/// back in, which is what makes a relayed message inert: `send_msg` compares
/// them against what the child is running, finds no change, and so neither
/// switches the model nor respawns for a new effort. A message must not
/// reconfigure the session it arrives at.
///
/// Deliberately unrestricted to the parent/child pair. A child reporting a
/// review summary upward and a parent handing a child extra context are the
/// same operation, and naming the relationship would only add a rule to get
/// wrong — the id is the address.
/// `carried` is the sender a forwarding Mac looked up, which this index cannot.
async fn send_message(send: SendMessage, carried: Option<MessageSender>, app: &Sink) -> Result<Response> {
    if send.prompt.trim().is_empty() {
        bail!("a message needs some text");
    }

    let target = store::get_session_index_item(&send.session_id)
        .await?
        .with_context(|| format!("no session {}", send.session_id))?;
    let target = crate::bots::current_chat(target).await;

    if target.session_id == send.from_session_id.clone().unwrap_or_default() {
        bail!("a session cannot send a message to itself");
    }

    let self_sent = carried.is_none();
    let mut from = match carried {
        Some(from) => Some(from),
        None => sender(send.from_session_id.as_deref()).await,
    };
    // `dray session send` from one bot's chat into another's is the exchange
    // `dray bot send` makes, and held to the same guards.
    let mut admitted = None;
    if let (true, Some(f)) = (self_sent, from.as_mut()) {
        if f.bot_id.is_some() && target.routine_run.is_none() {
            if let Some(to) = crate::bots::bot_at(&target.cwd).await {
                admitted = stamp_bot_message(f, &to, &send.prompt, false, app).await?;
            }
        }
    }
    let prompt = attribute(&send.prompt, from.as_ref());
    // A routine's run asking its bot something itself, not its report: the
    // run waits on the answer, so its turn ending is not the run ending.
    // Only a question to its own bot's chat, the one place an answer comes from.
    let asking_run = match from.as_ref().filter(|f| self_sent && f.routine == Some(true)) {
        Some(f) => store::get_session_index_item(&f.session_id)
            .await?
            .filter(|run| target.routine_run.is_none() && crate::bots::same_folder(&run.cwd, &target.cwd))
            .map(|run| run.session_id),
        None => None,
    };

    let manager = manager();
    let outcome = manager
        .send_msg(
            &target.session_id,
            &prompt,
            &[],
            // None named: a relayed message carries whatever it tags in its own
            // text, and must not re-aim the session it arrives at.
            &[],
            target.harness,
            target.model,
            target.effort,
            target.permission_mode,
            // The target's own, like everything beside it: a relayed message
            // must not move the session it arrives at onto another tier.
            target.fast,
            &target.cwd,
            None,
            false,
            None,
            None,
            false,
            None,
            false,
            None,
            from,
            None,
            None,
            app,
        )
        .await?;
    if let Some(admitted) = admitted {
        admitted.sent();
    }
    if let Some(run) = asking_run {
        crate::routines::asked(&run);
    }

    Ok(Response::Sent {
        queued: outcome.queued.is_some(),
    })
}

/// `dray bot new`: the bot alone, its chat starting on the first message to
/// it. A pick is checked here, while whoever named it can still fix it, and
/// kept on the bot for that chat.
async fn create_bot(create: dray_proto::CreateBot, caller: Option<&Caller>, app: &Sink) -> Result<Response> {
    let avatar = bots::face(create.shape.as_deref(), create.hue, create.colour.as_deref())?;
    let first_pick = match create.picks() {
        true => {
            let parent = calling(create.parent_session_id.as_deref(), caller).await?.map(|c| c.0);
            Some(first_pick(&create, parent.as_ref()).await?)
        }
        false => None,
    };
    let harness = first_pick.as_ref().map(|p| p.harness);
    // Which space is up is the app's to know, so one made here is in none.
    let bot = bots::create_bot_on(create.name, Some(avatar), None, first_pick).await?;
    crate::analytics::bot_created(harness, "cli");
    app.emit(bots::BOTS_CHANGED, ()).ok();
    Ok(Response::Bot { bot: bots::summary(bot).await })
}

/// What a new bot's flags come to, read as `dray session new` reads its own:
/// what is not named comes from the calling session.
async fn first_pick(create: &dray_proto::CreateBot, parent: Option<&SessionIndexItem>) -> Result<bots::FirstPick> {
    let harness = resolve_harness(create.harness.as_deref(), parent, &added_agent_ids().await)?;
    if !crate::binpath::agent_available(harness).await {
        bail!("{} isn't installed. {}, then make the bot again.", harness.label(), harness.install_advice());
    }
    let model = resolve_model(create.model.as_deref(), parent, harness).await?;
    let spec = crate::session::runnable_model_spec(harness, &model).await?;
    if let (Some(named), None) = (&create.model, &spec) {
        bail!("{}", unlisted_model(named, harness, lists_models(harness).await));
    }
    let label = spec.as_ref().map_or_else(|| model.to_string(), |m| m.label.clone());
    let asked = resolve_effort(create.effort.as_deref(), None, harness)?;
    let inherited = resolve_effort(None, parent, harness)?;
    let effort = effort_for(spec.as_ref(), asked, inherited, &label, harness)?;
    Ok(bots::FirstPick { harness, model, effort })
}

/// Why a named model `harness` has no row for is refused: its spawn would drop
/// the name and run the agent's own default. `listed`: the agent gave a list.
fn unlisted_model(named: &str, harness: Harness, listed: bool) -> String {
    let label = harness.label();
    match listed {
        true => format!("{label} has no model {named:?}"),
        false => format!("couldn't check {named:?}: {label} listed no models. Is it signed in on this machine?"),
    }
}

/// `dray bot send`: a message into a bot's chat, by the bot's name.
///
/// Nothing reports back, unlike a task's turns: the bot answers, if it wants
/// to, with a send of its own. A bot nobody has written to yet has no chat, so
/// the message opens one, on the agent its last chat ran — else the sender's.
/// `carried` is the sender a forwarding server looked up, as for [`send_message`],
/// and `ask_id` the question id it collects an `--ask`'s answer by (#1463).
async fn send_to_bot(
    send: SendToBot,
    carried: Option<MessageSender>,
    ask_id: Option<String>,
    app: &Sink,
) -> Result<Response> {
    if send.prompt.trim().is_empty() {
        bail!("a message needs some text");
    }
    let relayed = carried.is_some();
    // This index holds no session from the asking machine, so the answer is
    // kept here for that machine's server, which collects it by this id.
    let remote_ask = match (relayed && send.ask, ask_id) {
        (false, _) => None,
        (true, Some(id)) => Some(id),
        (true, None) => bail!(
            "--ask can't reach this machine from yours: update the Dray server on the asking machine, which collects the answer"
        ),
    };
    let bot = bots::find_bot(&send.bot).await?;
    let mut from = match carried {
        Some(from) => Some(from),
        None => sender(send.from_session_id.as_deref()).await,
    };
    if from.as_ref().is_some_and(|f| f.bot_id.as_deref() == Some(&bot.id)) {
        bail!("a bot cannot message itself");
    }
    let mut admitted = None;
    match from.as_mut() {
        // The exchange guards key on the sender's chat, which lives on its own
        // machine, as a relayed `dray session send` skips them too.
        Some(f) if f.bot_id.is_some() && !relayed => {
            admitted = stamp_bot_message(f, &bot, &send.prompt, send.ask, app).await?;
        }
        // A task or a routine run asking: no exchange to guard, and the answer
        // goes back to the session itself.
        Some(f) if send.ask => {
            f.ask = Some(true);
            f.ask_id = remote_ask.clone();
        }
        None if send.ask => bail!("--ask needs a session to pass the answer back to: run it from one"),
        _ => {}
    }
    // A run's turn ending is not the run ending while an answer is coming. Marked
    // once the question is sent: a failed send leaves nothing to wait on. A run
    // on another machine is marked there.
    let waiting_run = from
        .as_ref()
        .filter(|f| f.ask == Some(true) && f.routine == Some(true) && !relayed)
        .map(|f| f.session_id.clone());
    // Held from the lookup until a new chat is on the index, or two first
    // messages would each start an agent in the one folder.
    let lock = bots::first_chat_lock(&bot.id);
    let first = lock.lock().await;
    // Deleted while this waited: its folder is gone, and a chat started there
    // would outlive the bot.
    if !bots::list_bots().await?.iter().any(|b| b.id == bot.id) {
        bail!("bot {:?} was just deleted", bot.name);
    }
    // On file before the message can reach the bot, so the answer has a place
    // to land however fast it comes, and taken back if the send fails.
    if let (Some(id), Some(f)) = (&remote_ask, &from) {
        crate::remote_asks::expect(id, &bot.id, &f.title, f.machine.as_deref()).await?;
    }
    let sent = send_into_bot_chat(send, bot, from, first, waiting_run, app).await;
    if let (Some(admitted), Ok(_)) = (admitted, &sent) {
        admitted.sent();
    }
    if let (Some(id), Err(_)) = (&remote_ask, &sent) {
        crate::remote_asks::unexpect(id).await;
    }
    sent
}

/// The rest of [`send_to_bot`], once the bot is known to stand: into its chat,
/// or opening one. `first` is the bot's first-chat lock, held until a new chat
/// is on the index.
async fn send_into_bot_chat(
    send: SendToBot,
    bot: bots::Bot,
    from: Option<MessageSender>,
    first: tokio::sync::MutexGuard<'_, ()>,
    waiting_run: Option<String>,
    app: &Sink,
) -> Result<Response> {
    if let Some(chat) = bots::chat_of(&bot).await {
        drop(first);
        // The sender passed on, so a run's one-way note to a bot never reads as
        // a question it waits on (`asked` is for `dray session send` alone).
        let send = SendMessage { session_id: chat.session_id, prompt: send.prompt, from_session_id: send.from_session_id };
        let queued = matches!(send_message(send, from, app).await?, Response::Sent { queued: true });
        if let Some(run) = waiting_run {
            crate::routines::asked(&run);
        }
        return Ok(Response::BotSent { bot: bots::summary(bot).await, queued });
    }

    let calling = match send.from_session_id.as_deref() {
        Some(id) => store::get_session_index_item(id).await?,
        None => None,
    };
    let prompt = attribute(&send.prompt, from.as_ref());
    open_bot_chat(&bot, &prompt, calling, from, false, app).await?;
    if let Some(run) = waiting_run {
        crate::routines::asked(&run);
    }
    Ok(Response::BotSent { bot: bots::summary(bot).await, queued: false })
}

/// Starts `bot`'s chat on `prompt`, for a bot with none yet: on the agent its
/// last chat ran, else the pick it was made with, else `calling`'s, else Claude Code. `hidden` marks the
/// prompt as Dray's own, drawn as nothing, as a kickoff is. The caller holds
/// the bot's first-chat lock.
pub(crate) async fn open_bot_chat(
    bot: &bots::Bot,
    prompt: &str,
    calling: Option<SessionIndexItem>,
    from: Option<MessageSender>,
    hidden: bool,
    app: &Sink,
) -> Result<SessionIndexItem> {
    let own = bots::last_session_of(bot).await;
    let (harness, model, effort, fast) = match bot.first_pick.clone().filter(|_| own.is_none()) {
        // Never the sender's fast mode, a paid tier the pick did not name.
        Some(pick) => (pick.harness, pick.model, pick.effort, false),
        None => {
            let like = own.clone().or(calling);
            let harness = like.as_ref().map_or(Harness::ClaudeCode, |l| l.harness);
            let model = resolve_model(None, like.as_ref(), harness).await?;
            let effort = resolve_effort(None, like.as_ref(), harness)?;
            (harness, model, effort, resolve_fast(None, like.as_ref(), harness))
        }
    };
    // The bot's own stance, never the sender's: a Plan or bypass sender would
    // put the bot on a stance the reader never picked for it.
    let permission_mode = own.map_or(ApprovalPolicy::Auto, |o| o.permission_mode);
    let session_id = uuid::Uuid::now_v7().to_string();
    if hidden {
        bots::mark_dray_prompt(&session_id, prompt);
    }
    let sent = manager()
        .send_msg(
            &session_id, prompt, &[], &[], harness, model, effort, permission_mode, fast, &bot.path, None, false,
            None, None, true, None, false, Some(&bot.name), from, None, None, app,
        )
        .await;
    // A send that failed before logging the prompt left the mark behind.
    if hidden {
        bots::take_dray_prompt(&session_id, prompt);
    }
    let item = sent?.snapshot.map(|s| s.index_item).context("the bot's chat started but returned no index entry")?;
    app.emit(SESSION_CREATED, &item).ok();
    Ok(item)
}

/// Numbers a bot's message to `to` into its exchange and holds it to the
/// guards in [`bots::talk`]. A refusal fails the sending bot's command, with a
/// line in its chat where the user should know an exchange was cut. The caller
/// says whether the message then went.
async fn stamp_bot_message(
    from: &mut MessageSender,
    to: &bots::Bot,
    text: &str,
    ask: bool,
    app: &Sink,
) -> Result<Option<bots::talk::Admitted>> {
    let Some(from_bot) = from.bot_id.clone() else { return Ok(None) };
    let (chain, hop) = bots::talk::next_hop(&from.session_id);
    if let Err(refusal) = bots::talk::admit(&from_bot, &to.id, &chain, hop, text) {
        if let Some(text) = refusal.notice(&from.title, &to.name) {
            let harness =
                store::get_session_index_item(&from.session_id).await?.map_or(Harness::ClaudeCode, |i| i.harness);
            let payload = crate::events::AgentEventPayload::Notice { text, model: None };
            if let Err(e) = manager().post_event(&from.session_id, harness, payload, app).await {
                eprintln!("[bot guard notice err] {e:#}");
            }
        }
        bail!("{}", refusal.to_bot(&to.name));
    }
    let admitted = bots::talk::Admitted::new(&from.session_id, &to.id, &chain, text);
    from.chain = Some(chain);
    from.hop = Some(hop);
    from.ask = ask.then_some(true);
    Ok(Some(admitted))
}

/// How much of a task's last message a stall nudge carries; the tail, where an
/// agent puts its question.
const NUDGE_TAIL: usize = 4000;

/// Wakes the bot a stalled task belongs to, once per stall, as the app judges
/// it (`stalledTasks`). Sent from the task, the way its reports are, so the
/// bot's queue view and transcript treat it as one and the reader never sees
/// it. `problem` is what stands in the bot's way to fix through the task (a
/// conflict, failing checks); `ready` the number of a PR the reader can merge,
/// so the bot can name what to try first. Without either the task waits on the
/// reader. Bar a problem, the task's last message rides along, since the bot
/// has no way to read it.
///
/// Sent to the task's server, which for a task on another machine holds no
/// bot: there the nudge waits with the task's reports for the bot's server to
/// collect (#958). True once sent or kept, false where nobody will read it, so
/// the app never says a task is fixing what its bot never heard of.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn nudge_bot(
    session_id: String,
    problem: Option<String>,
    ready: Option<u32>,
    // The task's `modified` as the server judged it: a task that moved since
    // is no longer that stall. An app judges as it sends, so it names none.
    judged: Option<String>,
    sink: Sink,
) -> Result<bool, crate::Fail> {
    let Some(task) = store::get_session_index_item(&session_id).await? else {
        // A sub-task started on a machine further on: its own server nudges it.
        return forward_nudge(&session_id, problem, ready, judged).await;
    };
    if task.status == store::SessionStatus::InProgress || judged.is_some_and(|m| m != task.modified) {
        return Ok(false);
    }
    // Waiting on its own tester or sub-task, not on anyone: the child's
    // report wakes it. An app judging stalls itself cannot see that here.
    if crate::stalls::waits_on_child(&task).await {
        return Ok(false);
    }
    let chat = bots::bot_chat_of(&task).await;
    let owed = chat.is_none() && crate::remote_reports::owed(&session_id).await;
    let bot = chat.as_ref().map(|c| (c.session_id.clone(), c.harness));
    // A sub-task's nudge goes where its reports do: the task that started it
    // while that is live, else the nearest live session above it.
    let to = match &chat {
        Some(chat) if chat.session_id != task.session_id => store::live_ancestor(&task).await?.or(Some(chat.clone())),
        _ => chat,
    };
    // A sub-task idle with nothing to mend or merge waits on the task above
    // it, which already holds its report: an app judging stalls itself would
    // otherwise wake that task to be told so.
    let to_task = to.as_ref().zip(bot.as_ref()).is_some_and(|(to, (chat, _))| &to.session_id != chat);
    if to_task && problem.is_none() && ready.is_none() {
        return Ok(false);
    }
    let Some(route) = nudge_route(&task, to.as_ref(), owed) else { return Ok(false) };
    // The server judges stalls itself now (#1259), and an older app still
    // nudges beside it: whichever asks second is told it went.
    let mark = crate::stalls::nudge_mark(&task, problem.as_deref(), ready);
    if !crate::stalls::claim_nudge(&mark).await {
        return Ok(true);
    }
    // Only a bot's own task is triaged: a sub-task's nudge goes to the task
    // above it, which is no user, and a remote bot's harness is not known here.
    let triage = to.as_ref().zip(bot).filter(|(to, (chat, _))| &to.session_id == chat).map(|(_, (_, harness))| harness);
    let sent = send_nudge(&task, problem, ready, route, triage, &sink).await;
    match sent {
        Ok(()) => crate::stalls::note_nudged(mark).await,
        Err(_) => crate::stalls::release_nudge(&mark).await,
    }
    sent.map(|()| true).map_err(Into::into)
}

/// [`nudge_bot`] for a task this server tracks on another machine rather than
/// holds, passed to that machine.
async fn forward_nudge(
    session_id: &str,
    problem: Option<String>,
    ready: Option<u32>,
    judged: Option<String>,
) -> Result<bool, crate::Fail> {
    let machine = crate::remote_reports::machine_of(session_id).await.with_context(|| format!("no session {session_id}"))?;
    let saved = crate::machines::load()
        .await
        .into_iter()
        .find(|m| m.id == machine)
        .with_context(|| format!("no machine for {session_id}"))?;
    let args = serde_json::json!({ "sessionId": session_id, "problem": problem, "ready": ready, "judged": judged });
    let answer = tokio::time::timeout(crate::machines::SWEEP, crate::machines::call(&saved, "nudge_bot", args))
        .await
        .map_err(|_| anyhow::anyhow!("{} did not answer in time", saved.name))?
        .map_err(anyhow::Error::msg)?;
    Ok(answer.as_bool().unwrap_or(true))
}

/// Delivers a stall nudge on `route`, for [`nudge_bot`], which holds its claim.
/// With `triage`, the bot's harness, a stall only the user can move is settled
/// on that harness's cheapest model instead, and the bot is not woken.
async fn send_nudge(
    task: &SessionIndexItem,
    problem: Option<String>,
    ready: Option<u32>,
    route: NudgeRoute,
    triage: Option<Harness>,
    sink: &Sink,
) -> Result<()> {
    let session_id = task.session_id.clone();
    // A need written while the PR waited on review would outlive the review
    // on the ready row, since approving a PR does not move its task.
    if ready.is_some() && problem.is_none() && task.need.is_some() {
        store::set_session_need(&session_id, None).await?;
        announce_change(std::slice::from_ref(&session_id), sink).await;
    }
    let declined = store::was_declined(&session_id).await?;
    // A problem is the task's to mend, which only the bot can ask of it.
    if let (None, Some(harness)) = (&problem, triage) {
        if spared_by_triage(task, harness, ready, declined, sink).await {
            return Ok(());
        }
    }
    let idle = idle_since(&task.modified);
    let prompt = match (problem, ready) {
        (Some(problem), _) => format!("Stall nudge: this task has sat untouched for {idle}. {problem}"),
        (None, Some(n)) => format!(
            "Stall nudge: this task's PR #{n} is ready to merge and has sat for {idle}; the user merges it from the card. Its last message:\n\n{}",
            last_message_tail(&session_id).await?
        ),
        (None, None) if store::was_cut_off(&session_id).await? => format!(
            "Stall nudge: this task has sat idle for {idle}. Its sandbox stopped while it was working, which cut its \
             turn off: it is not waiting on the user. Message it to carry on. The last it wrote:\n\n{}",
            last_message_tail(&session_id).await?
        ),
        (None, None) if declined => format!(
            "Stall nudge: this task has sat idle for {idle}. The user declined a sign-in or secret it asked for, \
             so it is not waiting on them for that. Its last message:\n\n{}",
            last_message_tail(&session_id).await?
        ),
        // Never says the task waits on the user: the triage could not tell, and
        // a bot told so writes a need line for a task that asks for nothing.
        (None, None) => format!(
            "Stall nudge: this task has sat idle for {idle}. Its last message:\n\n{}",
            last_message_tail(&session_id).await?
        ),
    };
    match route {
        NudgeRoute::Chat(chat) => {
            let send = SendMessage { session_id: chat, prompt, from_session_id: Some(session_id) };
            send_message(send, None, sink).await?;
        }
        NudgeRoute::Outbox => {
            let parent = task.parent_session_id.as_deref().unwrap_or_default();
            crate::remote_reports::keep(&session_id, parent, &task.title, prompt).await?;
        }
    }
    Ok(())
}

/// Whether the stall triage (`bots::triage`) found the task only waiting on
/// the user and wrote its need line, so the bot need not wake. False on any
/// doubt or error, which wakes the bot as before.
async fn spared_by_triage(task: &SessionIndexItem, harness: Harness, ready: Option<u32>, declined: bool, sink: &Sink) -> bool {
    let id = &task.session_id;
    let Ok(last) = last_message_tail(id).await else { return false };
    let pr = crate::stalls::pr_of(task).await;
    let Some(need) = triage(harness, id, &last, pr.as_ref(), ready, declined).await else { return false };
    // A task that moved while the model read it is no longer this stall, and a
    // need written now would sit under the new work.
    let now = store::get_session_index_item(id).await.ok().flatten();
    if !now.is_some_and(|n| n.modified == task.modified && n.status != store::SessionStatus::InProgress) {
        return true;
    }
    let Some(need) = need else { return true };
    match store::set_session_need(id, Some(need)).await {
        Ok(_) => {
            announce_change(std::slice::from_ref(id), sink).await;
            true
        }
        Err(e) => {
            eprintln!("[stall triage need err] {id}: {e:#}");
            false
        }
    }
}

/// The triage's verdict on one stall: `Some` with the need to write where the
/// task only waits on the user, `None` to wake the bot.
async fn triage(harness: Harness, id: &str, last: &str, pr: Option<&crate::github::PrMark>, ready: Option<u32>, declined: bool) -> Option<Option<String>> {
    let last: String = last.chars().rev().take(NUDGE_TAIL).collect::<Vec<_>>().into_iter().rev().collect();
    match bots::triage::judge(harness, id, &last, pr, ready, declined).await {
        Ok(bots::triage::Verdict::User(need)) => Some(need),
        Ok(bots::triage::Verdict::Bot) => None,
        Err(e) => {
            eprintln!("[stall triage err] {id}: {e:#}");
            None
        }
    }
}

/// [`spared_by_triage`] for a bot's task on another machine, run on the bot's
/// server, which judges its stalls: `last` is its newest report, `pr` the PR
/// its machine last reported. The need is written on the task's machine, as
/// the bot's own `dray session need` would be, and comes back with its facts.
/// False for a sub-task there, whose nudge goes to a task, not a user.
pub(crate) async fn spared_remote(task: &SessionIndexItem, last: &str, pr: Option<&crate::github::PrMark>, ready: Option<u32>, sink: &Sink) -> bool {
    let id = &task.session_id;
    let Some(parent) = task.parent_session_id.as_deref() else { return false };
    let Ok(Some(chat)) = store::get_session_index_item(parent).await else { return false };
    if chat.archived || bots::bot_at(&chat.cwd).await.is_none() {
        return false;
    }
    let Some(need) = triage(chat.harness, id, last, pr, ready, false).await else { return false };
    // Moved while the model read it, by what its machine last said.
    if crate::stalls::last_known(id).await.is_none_or(|now| now.modified != task.modified) {
        return true;
    }
    // A ready stall clears a need left from the review wait, as its nudge would.
    let need = match need {
        Some(need) => need,
        None if task.need.is_some() => String::new(),
        None => return true,
    };
    let set = Request::SetNeed(dray_proto::SetNeed { session_id: id.clone(), need });
    match route_to(set, sink).await {
        Ok(_) => true,
        Err(e) => {
            eprintln!("[stall triage need err] {id}: {e:#}");
            false
        }
    }
}

/// Where a stall nudge goes: into the bot's chat or the live task above it on
/// this server, or into the outbox for a bot on another machine, which `owed`
/// says the task reports to.
#[derive(Debug, PartialEq)]
enum NudgeRoute {
    Chat(String),
    Outbox,
}

/// None for a task set aside, a chat settled, the bot's own chat, or a task
/// with no bot anywhere.
fn nudge_route(task: &SessionIndexItem, chat: Option<&SessionIndexItem>, owed: bool) -> Option<NudgeRoute> {
    if task.archived {
        return None;
    }
    match chat {
        Some(chat) if chat.archived || chat.session_id == task.session_id => None,
        Some(chat) => Some(NudgeRoute::Chat(chat.session_id.clone())),
        None => owed.then_some(NudgeRoute::Outbox),
    }
}

/// The last [NUDGE_TAIL] characters of a task's last message.
async fn last_message_tail(session_id: &str) -> Result<String> {
    let last = store::last_reply(session_id).await?.0.unwrap_or_else(|| "(it wrote none)".into());
    let chars: Vec<char> = last.chars().collect();
    Ok(chars[chars.len().saturating_sub(NUDGE_TAIL)..].iter().collect())
}

/// "45m", "2h", "3d" since an RFC3339 time; the app's `compactAge`.
fn idle_since(at: &str) -> String {
    let min = chrono::DateTime::parse_from_rfc3339(at)
        .map(|t| (chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_minutes().max(1))
        .unwrap_or(1);
    match min {
        ..60 => format!("{min}m"),
        60..1440 => format!("{}h", min / 60),
        _ => format!("{}d", min / 1440),
    }
}

/// Sends what a bot's child closed its turn with to the session that started it.
///
/// Every turn, not only the last one, and mechanical rather than left to the
/// child: a report the agent is asked to send is one it can forget, and the bot
/// is where the user is. The same path as `dray session send`, so the bot sees
/// it exactly as it would a message the child sent itself.
///
/// Boxed because the read loop calling it lives inside a harness's `init`, and
/// this send can reach `init` again: left unboxed, the compiler cannot name
/// either future without first naming the other.
pub fn report_to_parent(
    child_id: String,
    text: String,
    app: Sink,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
    Box::pin(async move {
        let Some(child) = store::get_session_index_item(&child_id).await? else {
            return Ok(());
        };
        let Some(parent_id) = child.parent_session_id.clone() else {
            return Ok(());
        };
        if child.archived {
            return Ok(());
        }
        if store::tree_parent(&child).await?.is_none() {
            // A bot's task started from another machine: its bot's server
            // collects this, since this one rarely holds a way back to it.
            if crate::remote_reports::owed(&child_id).await {
                crate::remote_reports::keep(&child_id, &parent_id, &child.title, text).await?;
            }
            return Ok(());
        }
        if !crate::bots::in_bot_tree(&child).await {
            return Ok(());
        }
        // The parent while it is live; once it is settled or deleted, the
        // nearest live session above it, up to the bot's chat.
        let Some(to) = store::live_ancestor(&child).await? else { return Ok(()) };
        let Some(from) = sender(Some(&child_id)).await else { return Ok(()) };
        deliver_report(to.session_id, text, from, app).await
    })
}

/// A task's report into the bot chat `parent_id`, from this machine's task or
/// one collected from another (#958). The same path as `dray session send`, so
/// the bot sees it exactly as it would a message the task sent itself.
pub fn deliver_report(
    parent_id: String,
    text: String,
    from: MessageSender,
    app: Sink,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
    Box::pin(async move {
        if let Some(to) = store::get_session_index_item(&parent_id).await? {
            crate::bots::moving::hold_report(&to.cwd).await;
        }
        // A settled chat — Start fresh, or the child put away — takes no more
        // reports: sending would resume a conversation the reader closed.
        if store::get_session_index_item(&parent_id).await?.is_none_or(|p| p.archived) {
            return Ok(());
        }
        let send = SendMessage { session_id: parent_id.clone(), prompt: text, from_session_id: Some(from.session_id.clone()) };
        send_message(send, Some(from), &app).await?;
        // Settling writes the flag and then stops the child, so a Start fresh
        // landing between the check above and this send resumed the chat it
        // had just closed. Read again and stop it: one landing after this read
        // waits on the slot lock the send held, and stops the child itself.
        if store::get_session_index_item(&parent_id).await?.is_some_and(|p| p.archived) {
            manager().settle(&parent_id).await?;
        }
        Ok(())
    })
}

/// Dray's hidden prompt into a bot's chat, a review (#973) or a compaction
/// (#1720): sent like the reader's own message, signed by nobody, and drawn as
/// nothing, as the kickoff is. Boxed for the reason [`report_to_parent`] is.
pub fn send_review(
    session_id: String,
    prompt: String,
    app: Sink,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
    Box::pin(async move {
        let Some(chat) = store::get_session_index_item(&session_id).await? else { return Ok(()) };
        // A settled chat stays settled: a review must not resume it.
        let chat = crate::bots::current_chat(chat).await;
        if chat.archived {
            return Ok(());
        }
        crate::bots::mark_dray_prompt(&chat.session_id, &prompt);
        let send = SendMessage { session_id: chat.session_id.clone(), prompt: prompt.clone(), from_session_id: None };
        let sent = send_message(send, None, &app).await;
        if sent.is_err() {
            crate::bots::take_dray_prompt(&chat.session_id, &prompt);
        }
        sent.map(drop)
    })
}

fn library_summary(bot: &bots::Bot, i: crate::library::LibraryItem) -> dray_proto::LibraryItemSummary {
    dray_proto::LibraryItemSummary {
        id: Some(i.id),
        bot: bot.name.clone(),
        kind: i.kind,
        target: i.target,
        title: i.title,
        added: i.added,
    }
}

/// What `dray bot routine` prints for a routine.
async fn routine_summary(r: crate::routines::Routine) -> dray_proto::RoutineSummary {
    let bot = bots::list_bots().await.ok().and_then(|l| l.into_iter().find(|b| b.id == r.bot_id));
    let last = r.last_result.as_ref();
    dray_proto::RoutineSummary {
        bot: bot.map_or(r.bot_id.clone(), |b| b.name),
        schedule: r.schedule.describe(),
        last_result: last.map(|l| match &l.text {
            Some(text) => format!("{}: {text}", l.outcome),
            None => l.outcome.clone(),
        }),
        last_run: last.map(|l| l.at.clone()),
        id: r.id,
        name: r.name,
        prompt: r.prompt,
        check: r.check,
        paused: r.paused,
        next_run: r.next_run,
    }
}

/// Starts one run of a routine (#972): a hidden session in the bot's folder on
/// its chat's agent, model and effort but always Auto, since a run has nobody
/// watching to answer a card or leave a plan by, with no worktree, whose parent
/// is the chat, so it reports back like a task. Not through `create_session`,
/// which refuses a bot's folder as a project; `session_id` was minted by the
/// caller and is stamped a run by `routines::pending_run`.
pub async fn start_routine_run(
    chat: &SessionIndexItem,
    bot: &crate::bots::Bot,
    session_id: &str,
    title: &str,
    prompt: &str,
    app: &Sink,
) -> Result<()> {
    let outcome = manager()
        .send_msg(
            session_id,
            prompt,
            &[],
            &[],
            chat.harness,
            chat.model.clone(),
            chat.effort,
            stance_on(chat.harness, ApprovalPolicy::Auto),
            chat.fast,
            &bot.path,
            None,
            false,
            None,
            None,
            true,
            Some(&chat.session_id),
            true,
            Some(title),
            None,
            None,
            None,
            app,
        )
        .await?;
    if let Some(snapshot) = outcome.snapshot {
        app.emit(SESSION_CREATED, &snapshot.index_item).ok();
    }
    Ok(())
}

/// The prompt as the receiving *agent* will read it, with its sender named.
///
/// This and [`user_message.from`](crate::events::MessageSender) carry the same
/// fact to two different readers, and both are needed because neither can do
/// the other's job.
///
/// The agent has no channel but this text. Verified against the CLI: every
/// control-request subtype carries a setting (`set_model`,
/// `set_permission_mode`, `interrupt`, `stop_task`, `initialize`) and none
/// carries metadata, unknown fields are dropped in silence rather than
/// refused, and `--append-system-prompt` is fixed at spawn. Codex is no
/// different — `codex exec` takes a prompt and nothing beside it. So a prefix
/// is not one option among several here; it is the only one.
///
/// The transcript, meanwhile, has the field and so never parses this line back
/// out. A title holding a bracket, a reworded prefix, or a harness whose prompt
/// is shaped differently would break a regex *silently* and leave a relayed
/// message looking like the user's own. A field is either there or it isn't.
///
/// Both built from one [`MessageSender`], so the two cannot name different
/// sessions. The id rides along because it is the address: the agent answers
/// with `dray send <id>` rather than paying a `dray ls` to work out who asked.
///
/// A sender on another machine is named with it. `dray session send <id>`
/// finds that machine where this one holds a token for it.
fn attribute(prompt: &str, from: Option<&MessageSender>) -> String {
    let Some(MessageSender { session_id, title, machine, bot_id, routine, ask, reply, .. }) = from else {
        return prompt.to_string();
    };
    let kind = if *routine == Some(true) {
        "routine"
    } else if bot_id.is_some() {
        "bot"
    } else {
        "session"
    };
    let on = machine.as_deref().map(|m| format!(" on {m}")).unwrap_or_default();
    if *reply == Some(true) {
        return format!(
            "[reply from the Dray {kind} \"{title}\" ({session_id}){on} to your question, passed back by Dray; it needs no answer]\n\n{prompt}"
        );
    }
    let asks = if *ask == Some(true) {
        "; it asks for an answer: end your turn with it, written for that bot, and Dray passes it back"
    } else {
        ""
    };
    format!("[message from the Dray {kind} \"{title}\" ({session_id}){on}{asks}]\n\n{prompt}")
}

/// Who this message is from, as data the transcript can draw.
///
/// `None` for a call from the user's own terminal — there is no session behind
/// it — and for one whose sender has since been deleted. One lookup answers for
/// both readers, so neither the prefix nor the card claims a session the index
/// can no longer name.
async fn sender(from_session_id: Option<&str>) -> Option<MessageSender> {
    let from = from_session_id?;
    let item = store::get_session_index_item(from).await.ok().flatten()?;
    // A routine's run sits in its bot's folder but is not the bot: named as the
    // routine, so the bot reads its own scheduled work rather than a colleague.
    if item.routine_run.is_some() {
        return Some(MessageSender {
            session_id: item.session_id,
            title: item.title,
            machine: None,
            bot_id: None,
            routine: Some(true),
            ..Default::default()
        });
    }
    // A bot is named as the bot rather than by its chat's title, so the reader
    // and the receiving agent both know which bot wrote.
    let bot = crate::bots::bot_at(&item.cwd).await;
    Some(MessageSender {
        session_id: item.session_id,
        title: bot.as_ref().map_or(item.title, |b| b.name.clone()),
        machine: None,
        bot_id: bot.map(|b| b.id),
        routine: None,
        ..Default::default()
    })
}

/// The caller's pick, else the parent's, else Claude Code.
/// `added` is the ACP agents added on this machine, each also reachable by its
/// bare id (`--harness omp`).
fn resolve_harness(
    requested: Option<&str>,
    parent: Option<&SessionIndexItem>,
    added: &[String],
) -> Result<Harness> {
    let Some(requested) = requested else {
        return Ok(parent.map(|p| p.harness).unwrap_or(Harness::ClaudeCode));
    };
    let bare = requested.strip_prefix(crate::harness::ACP_PREFIX).unwrap_or(requested);
    // A built-in name wins over an added id spelled the same; that agent is
    // still `acp:<id>`.
    let explicit = requested.starts_with(crate::harness::ACP_PREFIX);
    if let Some(builtin) = Harness::from_wire_name(requested).filter(|h| !explicit && h.acp_id().is_none()) {
        return Ok(builtin);
    }
    if added.iter().any(|id| id == bare) {
        return Ok(Harness::from_wire_name(&format!("{}{bare}", crate::harness::ACP_PREFIX))
            .context("bad agent id")?);
    }
    if requested.starts_with(crate::harness::ACP_PREFIX) {
        bail!("{bare} isn't added on this machine. Add it in Settings › Agents");
    }

    // Named outright, so it has to resolve to something this build offers. The
    // tolerant `Deserialize` is for values read *off the index*, and reusing it
    // here would let `--harness` invent one.
    Harness::from_wire_name(requested).with_context(|| {
        // Named from the table rather than listed here, or the sentence goes
        // on offering two of three — which is exactly how `pi` came to be
        // refused by an app that could already run it.
        let mut known: Vec<_> = Harness::ALL.into_iter().map(Harness::wire_name).collect();
        known.extend(added.iter().cloned());
        format!("unknown harness {requested:?} — try {}", known.join(", "))
    })
}

async fn added_agent_ids() -> Vec<String> {
    crate::harness::acp_agent::list().await.into_iter().map(|a| a.id).collect()
}

/// A bot's folder is its own notes, not a place to work, and a task there
/// would be read as the bot's own chat. Its history makes it a repository, so
/// without this a task would start in a worktree of it.
async fn refuse_bot_folder(project: &str) -> Result<()> {
    if crate::bots::bot_holding(project).await.is_some() {
        bail!(
            "a bot's folder is not a project — pass --project <repo path>, \
             or --no-worktree --project <folder> for work outside any repo"
        );
    }
    Ok(())
}

/// A leading `~` as the home of the machine reading it, so a path written for
/// another machine can name its home without knowing how it is spelled there.
fn expand_home(path: &str) -> String {
    let rest = match path {
        "~" => "",
        _ => match path.strip_prefix("~/") {
            Some(rest) => rest,
            None => return path.to_string(),
        },
    };
    match std::env::home_dir() {
        Some(home) => home.join(rest).to_string_lossy().trim_end_matches(['/', '\\']).to_string(),
        None => path.to_string(),
    }
}

fn resolve_project(create: &CreateSession, parent: Option<&SessionIndexItem>) -> Result<String> {
    project_from(create.project_path.as_deref(), parent).context(
        "no project to create the session in — pass --project, or run this from inside a repo",
    )
}

/// The caller's own answer wins, then the parent's. Canonicalized because
/// `projects.rs` canonicalizes at attach time: `/x/proj` and `/x/proj/` would
/// otherwise become two projects and split the sidebar's grouping.
fn project_from(requested: Option<&str>, parent: Option<&SessionIndexItem>) -> Option<String> {
    let raw = requested.or_else(|| parent.map(|p| p.project_path.as_str()))?;

    Some(
        dunce::canonicalize(raw)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| raw.to_string()),
    )
}

/// The calling session, or `None` for a call from a terminal. An id that names
/// nothing is an error, since every caller then nests or scopes by it.
/// The calling session and how many creates deep it sits: read from this
/// index, or carried by the Mac that forwarded the call, whose index holds it.
// ponytail: a child made on another machine walks only edges this index holds,
// so its own children see depth 1 there; carry depth on the row if that matters.
/// Whether a session started by `parent` is under a bot, and so runs hidden:
/// the bot is the one place its work is run from, and each task reports back
/// to it on its own. A forwarded caller says so itself, since the bot is in
/// no index here.
async fn under_bot(parent: Option<&SessionIndexItem>, caller: Option<&Caller>) -> bool {
    if caller.is_some_and(|c| c.bot_tree) {
        return true;
    }
    match parent {
        Some(p) => crate::bots::in_bot_tree(p).await,
        None => false,
    }
}

async fn calling(id: Option<&str>, caller: Option<&Caller>) -> Result<Option<(SessionIndexItem, usize)>> {
    if let Some(caller) = caller {
        return Ok(Some((caller.session.clone(), caller.depth)));
    }
    let Some(parent) = parent_of(id).await? else { return Ok(None) };
    let depth = depth_of(&parent).await?;
    Ok(Some((parent, depth)))
}

async fn parent_of(id: Option<&str>) -> Result<Option<SessionIndexItem>> {
    match id {
        Some(id) => Ok(Some(
            store::get_session_index_item(id).await?.with_context(|| format!("no session {id}"))?,
        )),
        None => Ok(None),
    }
}

fn summarize_draft(draft: StoredDraft) -> DraftSummary {
    DraftSummary {
        id: draft.id,
        prompt: draft.prompt,
        project_path: draft.project_path,
        harness: draft.harness.wire_name(),
        model: draft.model.as_str().to_string(),
        effort: draft.effort.map(|e| e.as_arg().to_string()),
        use_worktree: draft.use_worktree,
        created: draft.created,
    }
}

fn summarize(item: SessionIndexItem) -> SessionSummary {
    let own_worktree = Some(owns_worktree(&item));
    SessionSummary {
        session_id: item.session_id,
        title: item.title,
        cwd: item.cwd,
        project_path: item.project_path,
        branch: item.branch,
        own_worktree,
        worktree_name: item.worktree_name,
        // Through serde rather than a match, so a status added to the enum
        // cannot leave this arm reporting the wrong one.
        status: serde_json::to_value(item.status)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "idle".into()),
        modified: item.modified,
        parent_session_id: item.parent_session_id,
        hidden: item.hidden,
        machine: None,
        held: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Effort;

    /// A machine that failed to answer may hold the session, so a sweep never
    /// reads it as one without, and "no session" names it.
    #[test]
    fn a_sweep_tells_a_machine_without_the_session_from_one_not_asked() {
        use elsewhere::{located, unasked_note, Located};
        let answer = |id: &str, row: Result<serde_json::Value, String>| (id.to_string(), format!("{id}-name"), row);

        let found = located(vec![
            answer("a", Err("a-name: a-name did not answer in time".into())),
            answer("b", Ok(serde_json::json!({ "sessionId": "s" }))),
        ]);
        assert_eq!(found, Located::On("b".into()));

        assert_eq!(located(vec![answer("a", Ok(serde_json::Value::Null))]), Located::Missing(vec![]));

        let Located::Missing(unasked) = located(vec![
            answer("a", Ok(serde_json::Value::Null)),
            answer("b", Err("b-name: could not reach ws://127.0.0.1:9: refused".into())),
            answer("c", Err("c-name did not answer in time".into())),
        ]) else {
            panic!("found where nothing held it");
        };
        let note = unasked_note(&unasked);
        assert!(note.contains("b-name (could not reach ws://127.0.0.1:9: refused), c-name (c-name did not answer in time)"), "{note}");
        assert!(!note.contains("a-name"), "{note}");
    }

    /// Every error a listing gets from a sweep names its machine once.
    #[test]
    fn a_machine_not_listed_is_named_once() {
        use elsewhere::named_once;
        for (why, said) in [
            ("box: its sandbox is stopped", "box: its sandbox is stopped"),
            ("box: box did not answer in time", "box did not answer in time"),
            ("box closed the connection before it answered", "box closed the connection before it answered"),
            ("box's Dray server is too old", "box's Dray server is too old"),
            ("boxed in", "box: boxed in"),
        ] {
            assert_eq!(named_once("box", why), said);
        }
    }

    /// A create walks `route`, `dispatch` and `create_session` on the socket,
    /// and `answer_forward` on a bot's far machine, before `send_msg` spawns
    /// the agent deeper still, so those frames must stay small in a debug
    /// build (#2286). Inline they took 1.3 MB of the 2 MiB worker stack and
    /// overflowed this one; an empty prompt is refused before any I/O.
    #[test]
    fn a_create_runs_on_a_small_stack() {
        let create = || Request::CreateSession(CreateSession { prompt: " ".into(), ..Default::default() });
        let line = serde_json::to_string(&Envelope::new(create())).unwrap();
        let (local, forwarded) = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
                let app = Sink::new(|_, _| {});
                let local = runtime.block_on(route(create(), &app));
                let forward = Forward { line, ..Default::default() };
                (local, runtime.block_on(answer_forward(forward, app)))
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(local.unwrap_err().to_string(), "a session needs a prompt");
        let refused = matches!(&forwarded, Response::Error { message } if message == "a session needs a prompt");
        assert!(refused, "{forwarded:?}");
    }

    /// A settle forwarded to a task machine stops waiting once the machine is
    /// deleted under it, and still reports a real failure (#2218).
    #[tokio::test(start_paused = true)]
    async fn a_settle_ends_when_its_machine_goes() {
        use elsewhere::unless_gone;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let every = std::time::Duration::from_secs(3);
        let never = || std::future::pending::<Result<u8>>();

        // Hung on a deleted machine: done on the third look, not at the call's budget.
        let looks = AtomicUsize::new(0);
        let started = tokio::time::Instant::now();
        let gone = || async { looks.fetch_add(1, Ordering::SeqCst) >= 2 };
        assert!(unless_gone(never(), every, gone).await.is_none());
        assert_eq!(started.elapsed(), every * 3);

        // Answered: the answer, with the machine never looked for.
        let looked = AtomicUsize::new(0);
        let gone = || async { looked.fetch_add(1, Ordering::SeqCst) > 0 };
        assert_eq!(unless_gone(async { Ok(7) }, every, gone).await.map(Result::unwrap), Some(7));
        assert_eq!(looked.load(Ordering::SeqCst), 0);

        // Answered while a slow provider is still being asked: not held back by it.
        let started = tokio::time::Instant::now();
        let late = async {
            tokio::time::sleep(every + every / 3).await;
            Ok(9)
        };
        let slow = || async {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            false
        };
        assert_eq!(unless_gone(late, every, slow).await.map(Result::unwrap), Some(9));
        assert_eq!(started.elapsed(), every + every / 3);

        // Failed with the machine standing: the failure. Failed as it went: done.
        let refused = || async { Err::<u8, _>(anyhow::anyhow!("a turn is running")) };
        let failed = unless_gone(refused(), every, || async { false }).await;
        assert_eq!(failed.unwrap().unwrap_err().to_string(), "a turn is running");
        assert!(unless_gone(refused(), every, || async { true }).await.is_none());
    }

    /// A forwarded `'~'` is the home of the machine that runs the task.
    #[test]
    fn a_leading_tilde_is_this_machines_home() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(expand_home("~"), home.to_string_lossy());
        assert_eq!(expand_home("~/work"), home.join("work").to_string_lossy());
        assert_eq!(expand_home("~bob"), "~bob");
        assert_eq!(expand_home("/srv/x"), "/srv/x");
    }

    fn item(id: &str, parent: Option<&str>) -> SessionIndexItem {
        SessionIndexItem::new(
            id,
            Harness::ClaudeCode,
            "/p",
            "/p",
            None,
            None,
            "hi",
            ModelId::new("opus"),
            Some(Effort::High),
            ApprovalPolicy::Auto,
            false,
            parent,
        )
    }

    fn model(efforts: &[&str], default: Option<&str>) -> crate::models::Model {
        serde_json::from_value(serde_json::json!({
            "id": "m", "label": "M", "arg": "m", "efforts": efforts, "defaultEffort": default,
        }))
        .unwrap()
    }

    /// `dray session model`'s level: a named one the model lacks is refused
    /// rather than quietly swapped, and a model switched alone keeps the level
    /// the session ran at only where the new model has it.
    #[test]
    fn a_model_switch_keeps_or_refuses_effort() {
        let ladder = model(&["low", "medium", "high"], Some("medium"));
        let flat = model(&[], None);
        let cc = Harness::ClaudeCode;
        let pick = |spec, asked, current| effort_for(spec, asked, current, "M", cc);

        assert_eq!(pick(Some(&ladder), Some(Effort::Low), Some(Effort::High)).unwrap(), Some(Effort::Low));
        assert_eq!(pick(Some(&ladder), None, Some(Effort::High)).unwrap(), Some(Effort::High));
        assert_eq!(pick(Some(&ladder), None, Some(Effort::Max)).unwrap(), Some(Effort::Medium));
        assert_eq!(pick(Some(&flat), None, Some(Effort::High)).unwrap(), None);
        let refused = pick(Some(&ladder), Some(Effort::Max), None).unwrap_err().to_string();
        assert_eq!(refused, "M takes effort low, medium, high");
        assert_eq!(pick(Some(&flat), Some(Effort::Low), None).unwrap_err().to_string(), "M takes no effort level");
        assert!(pick(None, Some(Effort::Low), None).is_err());
        assert_eq!(pick(None, None, Some(Effort::Low)).unwrap(), Some(Effort::Low));
    }

    /// fx resolves any name, so only its list tells a typo from a model (#2358).
    #[test]
    fn a_bots_unlisted_model_is_refused_by_name() {
        assert_eq!(unlisted_model("typo", Harness::Fx, true), format!("{} has no model \"typo\"", Harness::Fx.label()));
        assert!(unlisted_model("typo", Harness::Fx, false).contains("signed in"));
    }

    /// The two harnesses' ladders share their names and not their scale —
    /// Codex starts at Medium where Claude's models start at High — so a
    /// parent's level must not cross onto a child on the other harness. It
    /// falls through to `None`, which resolves to that model's own default.
    #[test]
    fn an_effort_does_not_cross_harnesses() {
        let parent = item("a", None);

        assert_eq!(
            resolve_effort(None, Some(&parent), Harness::ClaudeCode).unwrap(),
            Some(Effort::High)
        );
        assert_eq!(resolve_effort(None, Some(&parent), Harness::Codex).unwrap(), None);
        // A level the caller named stands whatever the parent ran.
        assert_eq!(
            resolve_effort(Some("max"), Some(&parent), Harness::Codex).unwrap(),
            Some(Effort::Max)
        );
    }

    /// Same boundary the effort above stops at, for a nearer reason: a `true`
    /// carried onto a child on another harness turns on a paid tier on a
    /// different vendor's account. And the bare flag means "yes", never "no" —
    /// `--fast` absent has to inherit, or a session spawned by one already
    /// running fast would quietly drop to ordinary speed.
    #[test]
    fn fast_mode_inherits_within_one_harness_and_no_further() {
        let mut parent = item("a", None);
        parent.fast = true;

        assert!(resolve_fast(None, Some(&parent), Harness::ClaudeCode));
        assert!(!resolve_fast(None, Some(&parent), Harness::Codex));
        // Named outright, it stands whatever the parent ran — both ways.
        assert!(resolve_fast(Some(true), Some(&parent), Harness::Codex));
        assert!(!resolve_fast(Some(false), Some(&parent), Harness::ClaudeCode));
        // No parent at all is the ordinary terminal call: off.
        assert!(!resolve_fast(None, None, Harness::ClaudeCode));
    }

    /// A bot's chat on Plan or Ask every time must not hand that to its tasks,
    /// which run with nobody watching; an explicit flag still wins.
    #[test]
    fn a_bots_tasks_start_on_auto_unless_asked() {
        use ApprovalPolicy as A;
        let mut parent = item("a", None);
        parent.permission_mode = A::Manual;
        let cc = Harness::ClaudeCode;
        let stance = |asked, parent, bot, harness| resolve_stance(asked, parent, bot, harness).unwrap().0;

        assert_eq!(stance(None, Some(&parent), true, cc), A::Auto);
        assert_eq!(stance(None, Some(&parent), false, cc), A::Manual);
        assert_eq!(stance(Some("plan"), Some(&parent), true, cc), A::Plan);
        assert_eq!(stance(Some("bypassPermissions"), None, false, cc), A::BypassPermissions);
        // Named a stance the agent has none of, it gets the nearest one.
        assert_eq!(stance(Some("plan"), None, true, Harness::Codex), A::Manual);
        assert!(resolve_stance(Some("yolo"), None, true, cc).is_err());
    }

    /// A prompt-injected agent must not start a task freer than itself, so the
    /// flag is capped at the caller's stance, or at a bot's Auto where that is
    /// looser, and the lowering is said.
    #[test]
    fn a_requested_stance_never_beats_the_callers() {
        use ApprovalPolicy as A;
        let cc = Harness::ClaudeCode;
        let on = |mode| {
            let mut p = item("a", None);
            p.permission_mode = mode;
            p
        };

        for caller in [A::Plan, A::Manual, A::Auto] {
            let (got, note) = resolve_stance(Some("bypassPermissions"), Some(&on(caller)), false, cc).unwrap();
            assert_eq!(got, caller, "{caller:?}");
            assert!(note.unwrap().contains("bypassPermissions"));
        }
        let (got, note) = resolve_stance(Some("auto"), Some(&on(A::Plan)), false, cc).unwrap();
        assert_eq!((got, note.is_some()), (A::Plan, true));
        // A Plan bot's tasks start on Auto anyway, so asking for it is no escalation.
        let (got, note) = resolve_stance(Some("auto"), Some(&on(A::Plan)), true, cc).unwrap();
        assert_eq!((got, note), (A::Auto, None));
        let (got, _) = resolve_stance(Some("bypassPermissions"), Some(&on(A::Plan)), true, cc).unwrap();
        assert_eq!(got, A::Auto);
        // Asking for less than the caller has is always taken as asked.
        let (got, note) = resolve_stance(Some("plan"), Some(&on(A::Auto)), false, cc).unwrap();
        assert_eq!((got, note), (A::Plan, None));
        // Only a Bypass caller starts a Bypass task.
        let bypass = on(A::BypassPermissions);
        let (got, note) = resolve_stance(Some("bypassPermissions"), Some(&bypass), true, cc).unwrap();
        assert_eq!((got, note), (A::BypassPermissions, None));
    }

    /// A task on another machine finds no bot on its own server, and was
    /// answered as nudged with nothing sent, so the Tasks row said "Fixing"
    /// for a conflict nobody was told about.
    #[test]
    fn a_nudge_for_a_task_on_another_machine_waits_for_its_bot() {
        let task = item("t", Some("bot-chat"));
        let chat = item("bot-chat", None);
        assert_eq!(nudge_route(&task, Some(&chat), false), Some(NudgeRoute::Chat("bot-chat".into())));
        assert_eq!(nudge_route(&task, None, true), Some(NudgeRoute::Outbox));
        assert_eq!(nudge_route(&task, None, false), None);

        let mut settled = chat.clone();
        settled.archived = true;
        assert_eq!(nudge_route(&task, Some(&settled), false), None);
        assert_eq!(nudge_route(&chat, Some(&chat), false), None);
        let mut aside = task.clone();
        aside.archived = true;
        assert_eq!(nudge_route(&aside, None, true), None);
    }

    #[test]
    fn summary_spells_status_the_way_the_index_does() {
        let summary = summarize(item("a", None));
        assert_eq!(summary.status, "idle");
        assert_eq!(summary.session_id, "a");
    }

    #[test]
    fn the_callers_project_beats_the_parents() {
        let parent = item("a", None);
        // Neither path exists, so canonicalize falls through and the raw value
        // stands — which is the behaviour that matters here.
        assert_eq!(
            project_from(Some("/other"), Some(&parent)).as_deref(),
            Some("/other")
        );
        assert_eq!(project_from(None, Some(&parent)).as_deref(), Some("/p"));
        assert_eq!(project_from(None, None), None);
    }

    /// `dray draft ls` in a bot's chat answered "No drafts." over a full file:
    /// it was scoped to the bot's folder. Only a project named narrows it now.
    #[test]
    fn a_draft_listing_narrows_only_to_a_named_project() {
        let list = |all, path: Option<&str>| ListSessions {
            all,
            project_path: path.map(str::to_string),
            parent_session_id: Some("bot-chat".into()),
        };
        let bots = ["/home/u/.dray/bots/ops"];
        assert_eq!(draft_scope(&list(false, None), &bots), None);
        assert_eq!(draft_scope(&list(true, Some("/repo")), &bots), None);
        assert_eq!(draft_scope(&list(false, Some("/repo")), &bots).as_deref(), Some("/repo"));
        // What an older CLI sends from a bot's chat: the folder it ran in.
        assert_eq!(draft_scope(&list(false, Some("/home/u/.dray/bots/ops")), &bots), None);
        assert_eq!(draft_scope(&list(false, Some("/home/u/.dray/bots/ops/notes")), &bots), None);
    }

    /// The prefix is the receiving agent's only signal, so its two facts are
    /// pinned: the title it reads, and the id it can answer to.
    #[test]
    fn a_relayed_prompt_names_its_sender_and_the_id_to_reply_to() {
        let from = MessageSender {
            session_id: "abc-123".into(),
            title: "Fix the login redirect".into(),
            machine: None,
            bot_id: None,
            routine: None,
            ..Default::default()
        };
        let prompt = attribute("review is done", Some(&from));

        assert!(prompt.starts_with(
            "[message from the Dray session \"Fix the login redirect\" (abc-123)]\n\n"
        ));
        assert!(prompt.ends_with("review is done"));
    }

    /// A sender on another machine is named with it, so the agent knows where
    /// its answer goes.
    #[test]
    fn a_sender_on_another_machine_is_named() {
        let from = MessageSender {
            session_id: "abc-123".into(),
            title: "Fan out".into(),
            machine: Some("Maya's Mac".into()),
            bot_id: None,
            routine: None,
            ..Default::default()
        };
        assert_eq!(
            attribute("go", Some(&from)),
            "[message from the Dray session \"Fan out\" (abc-123) on Maya's Mac]\n\ngo"
        );
    }

    /// A bot is named as one, so the receiving agent knows a bot wrote rather
    /// than one of its tasks.
    #[test]
    fn a_bot_sender_is_named_as_a_bot() {
        let from = MessageSender {
            session_id: "abc-123".into(),
            title: "Ops".into(),
            machine: None,
            bot_id: Some("b1".into()),
            routine: None,
            ..Default::default()
        };
        assert_eq!(attribute("hi", Some(&from)), "[message from the Dray bot \"Ops\" (abc-123)]\n\nhi");
    }

    /// An `--ask` tells the receiver how to answer, and the answer passed back
    /// tells the asker it needs none, which is what ends the exchange.
    #[test]
    fn an_ask_and_its_passed_back_answer_say_so() {
        let ask = MessageSender {
            session_id: "abc".into(),
            title: "Ops".into(),
            bot_id: Some("b1".into()),
            ask: Some(true),
            ..Default::default()
        };
        assert!(attribute("ci?", Some(&ask))
            .starts_with("[message from the Dray bot \"Ops\" (abc); it asks for an answer: end your turn with it"));
        let reply = MessageSender { ask: None, reply: Some(true), ..ask };
        assert_eq!(
            attribute("green", Some(&reply)),
            "[reply from the Dray bot \"Ops\" (abc) to your question, passed back by Dray; it needs no answer]\n\ngreen"
        );
    }

    /// A prompt from the user's own terminal has no sender, and must reach the
    /// agent exactly as it was typed.
    #[test]
    fn an_unattributed_prompt_is_left_alone() {
        assert_eq!(attribute("just do it", None), "just do it");
    }

    /// Naming the wrong half is worse than naming neither: the reader runs a
    /// command that cannot fix what they have.
    #[test]
    fn the_mismatch_names_whichever_side_is_behind() {
        assert!(mismatch(PROTOCOL_VERSION - 1).contains("dray update"));
        assert!(mismatch(PROTOCOL_VERSION + 1).contains("update the Dray app"));
        assert!(!mismatch(PROTOCOL_VERSION + 1).contains("dray update"));
    }

    /// CLI 0.9.0 stamps v6 on everything a stable 0.26.0 app can run, and
    /// cli-v0.8.0 stamps v6 on everything — both have to be answered here, or
    /// one release of either half breaks the other.
    #[test]
    fn a_line_in_the_spoken_range_is_answered_and_one_outside_is_refused() {
        let line = |v: u32| format!(r#"{{"v":{v},"cmd":"create_session","prompt":"hi"}}"#);

        assert_eq!(refusal(&line(OLDEST_SPOKEN)), None);
        assert_eq!(refusal(&line(PROTOCOL_VERSION)), None);
        assert!(refusal(&line(OLDEST_SPOKEN - 1)).unwrap().contains("dray update"));
        assert!(refusal(&line(PROTOCOL_VERSION + 1))
            .unwrap()
            .contains("update the Dray app"));
    }

    /// Every harness the app can run is reachable by name from the CLI.
    ///
    /// This was a hand-written match of two arms, so `--harness pi` was
    /// refused by an app that could already spawn one — and the refusal named
    /// the two it did know, which read as pi not being a harness at all rather
    /// than as this function being behind.
    #[test]
    fn every_harness_can_be_asked_for_by_name() {
        for harness in Harness::ALL {
            let name = harness.wire_name();
            assert_eq!(
                resolve_harness(Some(&name), None, &[]).unwrap(),
                harness,
                "{name} is not reachable from the CLI"
            );
        }
    }

    /// And an unknown one is refused with every name it could have taken.
    #[test]
    fn an_unknown_harness_is_refused_by_naming_the_real_ones() {
        let err = resolve_harness(Some("nope"), None, &[]).unwrap_err().to_string();

        for harness in Harness::ALL {
            assert!(err.contains(&harness.wire_name()), "{err} omits a harness");
        }
    }

    /// An added agent answers to its bare id and its `acp:` name; one not
    /// added is refused by name rather than spawned and failed.
    #[test]
    fn an_added_agent_is_asked_for_by_its_id() {
        let added = vec!["kiro".to_string()];
        let by_id = resolve_harness(Some("kiro"), None, &added).unwrap();
        assert_eq!(by_id.acp_id(), Some("kiro"));
        assert_eq!(resolve_harness(Some("acp:kiro"), None, &added).unwrap(), by_id);
        let err = resolve_harness(Some("acp:goose"), None, &added).unwrap_err().to_string();
        assert!(err.contains("isn't added"), "{err}");
        // An added `opencode` leaves the built-in where it was.
        let added = vec!["opencode".to_string()];
        assert_eq!(resolve_harness(Some("opencode"), None, &added).unwrap(), Harness::OpenCode);
        assert_eq!(resolve_harness(Some("acp:opencode"), None, &added).unwrap().acp_id(), Some("opencode"));
    }

    /// A private dir of its own per test, short enough for a socket path's
    /// 108-byte limit.
    #[cfg(unix)]
    fn socket_dir(name: &str) -> std::path::PathBuf {
        use std::os::unix::fs::DirBuilderExt;

        let dir = std::env::temp_dir().join(format!("dray-sock-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).unwrap();
        dir
    }

    /// A connection reaching the listener, proven by the accept landing.
    #[cfg(unix)]
    async fn reaches(socket: &Socket, path: &Path) {
        let client = UnixStream::connect(path).await.expect("connect");
        socket.listener.accept().await.expect("accept");
        drop(client);
    }

    #[cfg(unix)]
    #[test]
    fn the_path_state_follows_the_inode() {
        let missing = || Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        let denied = || Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));

        assert_eq!(path_state((1, 2), Ok((1, 2))), PathState::Ours);
        assert_eq!(path_state((1, 2), Ok((1, 3))), PathState::Other((1, 3)));
        assert_eq!(path_state((1, 2), Ok((9, 2))), PathState::Other((9, 2)));
        assert_eq!(path_state((1, 2), missing()), PathState::Gone);
        assert_eq!(path_state((1, 2), denied()), PathState::Ours);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_socket_still_in_place_is_left_alone() {
        let dir = socket_dir("kept");
        let path = dir.join("dray.sock");
        let mut socket = Socket::bind(&path).unwrap();

        assert!(!socket.heal(&path).await);
        reaches(&socket, &path).await;
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_deleted_socket_is_bound_again() {
        let dir = socket_dir("deleted");
        let path = dir.join("dray.sock");
        let mut socket = Socket::bind(&path).unwrap();

        std::fs::remove_file(&path).unwrap();
        assert!(UnixStream::connect(&path).await.is_err());

        assert!(socket.heal(&path).await);
        reaches(&socket, &path).await;
        std::fs::remove_dir_all(&dir).ok();
    }

    /// `rm -rf ~/.dray` takes the directory too, and the rebind brings it back
    /// private.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_deleted_directory_is_made_again_private() {
        use std::os::unix::fs::PermissionsExt;

        let dir = socket_dir("dir-gone");
        let path = dir.join("dray.sock");
        let mut socket = Socket::bind(&path).unwrap();

        std::fs::remove_dir_all(&dir).unwrap();

        assert!(socket.heal(&path).await);
        reaches(&socket, &path).await;

        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&path), 0o600);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A session's log write can recreate the directory before the check runs,
    /// under a `022` umask. The rebind narrows it rather than refusing it.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_directory_recreated_open_is_narrowed_and_bound() {
        use std::os::unix::fs::PermissionsExt;

        let dir = socket_dir("dir-open");
        let path = dir.join("dray.sock");
        let mut socket = Socket::bind(&path).unwrap();

        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::create_dir_all(dir.join("sessions")).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert!(socket.heal(&path).await);
        reaches(&socket, &path).await;
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn the_socket_outlives_a_failed_accept() {
        let dir = socket_dir("failing");
        let path = dir.join("dray.sock");
        crate::test_accept::outlives_failed_accepts(move |fd| async move {
            let mut socket = Socket::bind(&path).unwrap();
            socket.listener = UnixListener::from_std(fd.into()).unwrap();
            accept_callers(socket, &path, Sink::new(|_, _| {})).await
        });
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The case seen live (#801): a copied socket file with nothing behind it.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_dead_socket_file_in_its_place_is_replaced() {
        let dir = socket_dir("dead");
        let path = dir.join("dray.sock");
        let mut socket = Socket::bind(&path).unwrap();

        let stale = dir.join("stale.sock");
        // Bound and never listening. One that listened would still take
        // connections while another test's spawn holds a copy of it.
        let unheard = tokio::net::UnixSocket::new_stream().unwrap();
        unheard.bind(&stale).unwrap();
        std::fs::rename(&stale, &path).unwrap();
        assert!(UnixStream::connect(&path).await.is_err());

        assert!(socket.heal(&path).await);
        reaches(&socket, &path).await;
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Two processes on one path must not take it from each other in turn.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_live_socket_in_its_place_is_left_to_its_owner() {
        let dir = socket_dir("live");
        let path = dir.join("dray.sock");
        let mut socket = Socket::bind(&path).unwrap();

        let other = Socket::bind(&path).unwrap();

        assert!(!socket.heal(&path).await);
        assert_eq!(socket.yielded, Some(other.id));

        // The probe above reached the owner; drain it so the next proof is clean.
        other.listener.accept().await.unwrap();

        assert!(!socket.heal(&path).await);
        reaches(&other, &path).await;
        std::fs::remove_dir_all(&dir).ok();
    }
}
