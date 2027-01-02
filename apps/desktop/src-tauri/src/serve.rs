//! `dray-serve`: the core over one WebSocket, with no Tauri in the process.
//! The wire mirrors Tauri's own `invoke` and `listen`, so the frontend reaches
//! either through one wrapper. See SERVE-PLAN.md.
//!
//! ```text
//! → {"v":1,"token":"…"}                         first frame, always
//! ← {"v":1}                                     or {"err":"…"} and close
//! → {"id":1,"cmd":"send_msg","args":{…}}        args exactly as `invoke` sends them
//! ← {"id":1,"ok":…}  or  {"id":1,"err":…}       err as a rejected `invoke` carries it
//! ← {"event":"agent_event","payload":{…}}       every event, to every client
//! → {"cancel":1}                                drop call 1 unanswered; reads only
//! ```
//!
//! A hello carrying `"deflate":true` gets every frame from [`DEFLATE_FLOOR`]
//! up as a binary frame of raw-deflated JSON — see [`frame_out`]. A server
//! that never heard of the field ignores it, so no version moves.
//!
//! `{"cmd":"set_open_chats","args":{"sessions":["…"]}}` has a client sent what
//! only an open chat draws for those chats alone — see [`open_chats`].
//!
//! The Mac app connects to its own server with `"host":{"browser":…}` in the
//! hello, which lets the server call back into it — see [`host_call`]:
//!
//! ```text
//! ← {"call":1,"cmd":"request","args":{…}}       the server asking the app
//! → {"reply":1,"ok":…}  or  {"reply":1,"err":"…"}
//! ```

use crate::{
    files, git,
    github::{self, MergeMethod},
    harness::Harness,
    issues::{self, IssuePriority, IssueQuery, IssueTracker},
    events::ApprovalPolicy,
    models::{Effort, ModelId},
    open_chats::{drawn_only_open, Tails},
    sink::Sink,
    store,
};
use anyhow::{Context, Result};
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex, OnceLock},
    task,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{broadcast, mpsc},
};
use tokio_tungstenite::tungstenite::{
    handshake::server::{ErrorResponse, Request, Response},
    http::StatusCode,
    protocol::{Role, WebSocketConfig},
    Message, Utf8Bytes,
};
use tokio_tungstenite::WebSocketStream;

/// The serve wire's version, checked in the first frame before anything else
/// is read. Bump it when a change would leave the other side doing the wrong
/// thing without saying so — the rule `dray_proto::PROTOCOL_VERSION` follows.
/// The frontend states it again in `transport.ts`.
pub const PROTOCOL: u32 = 1;

/// A hello's refusal for a token this server does not hold.
pub const WRONG_TOKEN: &str = "wrong token";

/// Frames shorter than this go out as text even to a client that asked for
/// deflate: an event or a short reply saves too little to be worth the CPU.
/// Low enough to take one tool call's events and a page of cut ones, which
/// are what a transcript read as a first frame asks for after it: at 16KB
/// both went out whole, a cut page larger on the wire than the uncut one.
const DEFLATE_FLOOR: usize = 4 * 1024;

/// Half the default level's time on a long session list (3.8ms against 7.1ms
/// for 470KB) for about 6% more bytes, now that every phone asks too.
const DEFLATE_LEVEL: Compression = Compression::new(3);

/// One outgoing frame. A transcript page is 0.6–1.3MB of JSON and deflates
/// about 4.7×, which on a slow link is most of the wait — and tungstenite
/// has no permessage-deflate to do it for us.
pub fn frame_out(text: impl Into<Utf8Bytes>, deflate: bool) -> Message {
    // Scoped here: `std::io::Read` at module level collides with tokio's
    // `AsyncReadExt::chain` in the upload path.
    use std::io::Write;
    let text = text.into();
    if !deflate || text.len() < DEFLATE_FLOOR {
        return Message::Text(text);
    }
    let mut encoder = DeflateEncoder::new(Vec::with_capacity(text.len() / 4), DEFLATE_LEVEL);
    match encoder.write_all(text.as_bytes()).and_then(|()| encoder.finish()) {
        Ok(bytes) => Message::binary(bytes),
        Err(_) => Message::Text(text),
    }
}

/// The most a binary frame may inflate to: tungstenite's own default cap on a
/// message, so a deflated frame can carry nothing a text one could not.
const INFLATED_CAP: u64 = 64 << 20;

/// The JSON text an incoming frame carries, inflating a binary one. `None`
/// for a binary frame that is not deflate or would inflate past
/// [`INFLATED_CAP`] — a few KB can expand to gigabytes, and the app reads
/// these from servers it does not control.
pub fn frame_in(message: Message) -> Option<String> {
    use std::io::Read;
    match message {
        Message::Text(text) => Some(text.to_string()),
        Message::Binary(bytes) => {
            let mut text = String::new();
            DeflateDecoder::new(&bytes[..])
                .take(INFLATED_CAP + 1)
                .read_to_string(&mut text)
                .ok()?;
            (text.len() as u64 <= INFLATED_CAP).then_some(text)
        }
        _ => None,
    }
}

/// How far one client may fall behind the event stream before it is dropped.
/// A dropped client reconnects and re-reads; a silently skipped `agent_event`
/// would leave a transcript wrong with nothing to say so.
const EVENT_BACKLOG: usize = 4096;

/// How far one client may fall behind a terminal's output. Past it the client
/// skips ahead rather than being dropped: each chunk carries its offset, and a
/// gap makes the client fetch the screen again.
const TERMINAL_BACKLOG: usize = 256;

/// How far a terminal's output may run ahead of what a client's emulator has
/// parsed (`terminal_ack`). Past it the rest is skipped and the client fetches
/// the screen again: unchecked, a `yes` flood queued faster than WebKit drew
/// it, and the WebContent process grew 340MB and kept most of it after.
const TERMINAL_WINDOW: u64 = 512 * 1024;

/// What a connection knows of a terminal it opened: how far its emulator has
/// parsed, and whether it has been told output was skipped since it opened.
/// The gap goes out with the first skipped chunk, never on a later ack: a
/// client that has acked all it was sent acks nothing more, so a gap held for
/// its ack froze the screen for good after a burst (#1988).
#[derive(Default)]
struct Watch {
    parsed: u64,
    gapped: bool,
}

/// Tells the client its copy of these terminals has a hole: it fetches the
/// screen again, which reopens its window.
fn gap_frame(terminals: &[&str]) -> String {
    json!({ "event": "terminal_gap", "payload": { "terminals": terminals } }).to_string()
}

/// One chunk of a terminal's output: its id, where it ends, its frame.
struct TerminalChunk {
    id: String,
    end: u64,
    frame: String,
}

/// How long a connection may take to prove itself — the `/file` head, or the
/// handshake plus hello — before it is dropped. Everything before the token is
/// checked is somebody unknown spending this process's memory.
const ADMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// How much a client may send on its socket before its token is accepted. A
/// hello is a few hundred bytes.
const BEFORE_TOKEN: usize = 64 * 1024;

/// How long a `/file` connection waits for its next request. A player asks
/// for range after range, and through the relay a fresh connection is a TCP
/// and TLS handshake, a cold window and one of the few new connections the
/// relay lets an address open a second.
const KEEP_ALIVE: std::time::Duration = std::time::Duration::from_secs(30);

/// The most a `/file` request head may hold. Its URL carries a token and a
/// path; nothing a real client sends comes near this.
const FILE_HEAD_LIMIT: u64 = 16 * 1024;

/// A piped port's socket can die without closing, as any remote socket can, and
/// nothing else would ever end a page's idle hot-reload connection. Both ends
/// ping, so each hears the other however one-way the traffic is.
const PIPE_PING: std::time::Duration =
    if cfg!(test) { std::time::Duration::from_millis(100) } else { std::time::Duration::from_secs(15) };
const PIPE_SILENCE: std::time::Duration =
    if cfg!(test) { std::time::Duration::from_secs(3) } else { std::time::Duration::from_secs(45) };

/// Where a server writes the port it listens on for the app, then its
/// [`exe_stamp`], then its pid. The Mac's background server lets the OS pick
/// its port each start, so it never collides with a `dray-serve` on 7317.
pub const PORT_FILE: &str = "serve-port";

/// Where launchd writes the Mac server's stdout and stderr.
pub const SERVER_LOG: &str = "server.log";

/// Set by [`run_beside_app`].
static BESIDE_APP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this server is an installed app's own, with a window to ask. The
/// Tauri build's always is. One built without `desktop` learns it as it starts,
/// being the same code as a `dray-serve`.
pub fn beside_app() -> bool {
    cfg!(feature = "desktop") || BESIDE_APP.load(std::sync::atomic::Ordering::Relaxed)
}

/// The listener that takes hosts, in [`run_beside_app`] alone.
static HOSTS_ON: std::sync::OnceLock<u16> = std::sync::OnceLock::new();

/// Runs the server until the process ends.
pub async fn run(port: u16) -> Result<()> {
    run_as(port, false).await
}

/// [`run`] for an app built without Tauri, whose own binary is its server: what
/// [`run_mac`] is to the Tauri app. The app and the island are let in as what
/// they are, so Remote access never fronts this listener and binds its own.
///
/// Boxed in here: an `async fn` is compiled where it is awaited, and with it
/// every one it awaits, so the app would hold the whole server twice.
#[inline(never)]
pub fn run_beside_app() -> futures_util::future::LocalBoxFuture<'static, Result<()>> {
    Box::pin(async {
        BESIDE_APP.store(true, std::sync::atomic::Ordering::Relaxed);
        run_as(0, true).await
    })
}

async fn run_as(port: u16, beside_app: bool) -> Result<()> {
    if let Ok(exe) = std::env::current_exe() {
        let _ = STARTED_FROM.set((exe.clone(), stamp_of(&exe)));
    }
    // Taken off the environment so no agent inherits it.
    #[cfg(target_os = "linux")]
    if std::env::var_os(dray_proto::SELF_RESTART_ENV).is_some() {
        std::env::remove_var(dray_proto::SELF_RESTART_ENV);
        RESTARTS_ITSELF.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let sink = Sink::new(|event, payload| HUB.publish(event, &payload));
    let home = start_core(sink.clone()).await?;
    // Here and not in `start_core`: This Mac's agents are the app's to update.
    tokio::spawn(crate::agent_upkeep::run(sink.clone()));
    // A login shell, which a heavy profile makes slow, so not before the bind.
    // The heartbeat reads it, and a cloud machine's welcome (`wake_route`).
    let beat_home = home.clone();
    tokio::spawn(async move {
        if let Some(sandbox) = crate::cloud_machine::this_machine().await {
            #[cfg(not(feature = "desktop"))]
            tokio::spawn(auto_update(beat_home.clone()));
            crate::cloud_machine::heartbeat(beat_home, sandbox).await;
        }
    });

    // Before the bind: a client that connects must find the restored sessions.
    crate::cloud_machine::restore_pending(&home, sink.clone()).await;
    // Before the bind too, so no agent starts ahead of it and waits on a prompt.
    #[cfg(target_os = "linux")]
    crate::cloud_machine::open_keyring(&home).await;

    let (token, token_path) = mint_token().await?;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("could not bind {addr}"))?;
    write_port_file(&home, listener.local_addr()?.port()).await?;
    // Remote access fronts this listener rather than binding one of its own,
    // unless it takes hosts: a client from outside could then say it is the
    // island, and be given other machines' tokens.
    let port = listener.local_addr()?.port();
    if beside_app {
        let _ = HOSTS_ON.set(port);
    } else {
        crate::remote_access::fronts(port);
    }
    tokio::spawn(crate::remote_access::start(sink.clone()));
    tokio::spawn(crate::share::warm());

    eprintln!(
        "dray-serve listening on ws://{}, token in {}",
        listener.local_addr()?,
        token_path.display()
    );

    listen(listener, HUB.clone(), sink, token.into(), home.join(dray_proto::TUNNEL_URL_FILE).into(), beside_app).await
}

/// The Mac's background server: the app's own binary, run by launchd with
/// `--serve`. It is [`run`] on a port the OS picks, written to [`PORT_FILE`]
/// for the app, with Remote access served from the setting as the app used to.
/// See MAC-SERVER-PLAN.md.
#[cfg(feature = "desktop")]
pub async fn run_mac() -> Result<()> {
    let sink = Sink::new(|event, payload| HUB.publish(event, &payload));
    let home = start_core(sink.clone()).await?;
    // launchd appends stdout and stderr here for the life of the login, so
    // past 10MB it starts over. The fd launchd opened is `O_APPEND`, so the
    // next line lands at the start of the emptied file.
    let log = home.join(SERVER_LOG);
    if std::fs::metadata(&log).is_ok_and(|m| m.len() > 10 << 20) {
        let _ = std::fs::OpenOptions::new().write(true).open(&log).and_then(|f| f.set_len(0));
    }

    let (token, _) = mint_token().await?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.context("could not bind a local port")?;
    let port = listener.local_addr()?.port();
    write_port_file(&home, port).await?;
    tokio::spawn(crate::remote_access::start(sink.clone()));

    // launchd, and Quit and stop sessions in dev, stop the server with SIGTERM.
    #[cfg(unix)]
    tokio::spawn(async {
        use tokio::signal::unix::{signal, SignalKind};
        let (Ok(mut term), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) else {
            return;
        };
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => {}
        }
        shut_down(0).await;
    });
    // Windows has no SIGTERM; a stop there is `TerminateProcess`, which no
    // handler sees. Ctrl-C reaches a server run in a console.
    #[cfg(windows)]
    tokio::spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            shut_down(0).await;
        }
    });

    eprintln!("dray --serve listening on 127.0.0.1:{port}, home {}", home.display());
    listen(listener, HUB.clone(), sink, token.into(), home.join(dray_proto::TUNNEL_URL_FILE).into(), true).await
}

/// Written by `dray-serve` too, so a Dray app installed later on a Mac
/// already serving finds this server rather than starting one of its own.
async fn write_port_file(home: &Path, port: u16) -> Result<()> {
    crate::dray_account::listening_on(port);
    let stamp = exe_stamp().unwrap_or_default();
    store::write_atomic(&home.join(PORT_FILE), format!("{port}\n{stamp}\n{}\n", std::process::id())).await
}

/// The executable's modified time, which moves when an update lands or cargo
/// rebuilds. The server writes the one it started from under its port; the
/// app compares it with the file now to tell a server running old code.
pub fn exe_stamp() -> Option<String> {
    stamp_of(&executable()?)
}

/// The file this process was started from. An AppImage's binary runs out of a
/// FUSE mount that lives only as long as the app, so the server is started from
/// the AppImage itself and judged by its stamp — the file an update replaces.
pub fn executable() -> Option<PathBuf> {
    #[cfg(all(target_os = "linux", feature = "desktop"))]
    if let Some(image) = appimage() {
        return Some(image);
    }
    std::env::current_exe().ok()
}

/// `$APPIMAGE`, only while this binary really runs from an AppImage's mount —
/// Tauri's own test. A terminal started from some other AppImage hands the
/// variable down to anything run in it.
/// The environment changes that take back what an AppImage's AppRun added:
/// every entry pointing into an AppImage mount, dropped from every variable,
/// and a variable left with nothing removed. `None` means remove.
///
/// AppRun prepends its mount to `PATH`, `LD_LIBRARY_PATH`, GStreamer's and
/// GTK's paths and more, and keeps no copy of what was there. Inherited as is,
/// an agent's `git` loads the bundle's libraries, and a relaunched app reads
/// the old mount's — which pins that mount, and the replaced AppImage under
/// it, for as long as the new one runs. The app itself needs them, so this is
/// for what it spawns, and for the headless server's own.
#[cfg(all(target_os = "linux", feature = "desktop"))]
pub fn appimage_env_undo() -> Vec<(std::ffi::OsString, Option<std::ffi::OsString>)> {
    use std::os::unix::ffi::OsStringExt;
    let mount = std::env::temp_dir().join(".mount_").into_os_string().into_vec();
    undo_mount_entries(std::env::vars_os(), &mount)
}

#[cfg(all(target_os = "linux", feature = "desktop"))]
fn undo_mount_entries(
    vars: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    mount: &[u8],
) -> Vec<(std::ffi::OsString, Option<std::ffi::OsString>)> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let mut undo = Vec::new();
    for (key, value) in vars {
        if key == "APPIMAGE" {
            continue;
        }
        let bytes = value.as_bytes();
        if !bytes.windows(mount.len()).any(|w| w == mount) {
            continue;
        }
        let kept: Vec<&[u8]> = bytes
            .split(|b| *b == b':')
            .filter(|entry| !entry.is_empty() && !entry.starts_with(mount))
            .collect();
        let value = (!kept.is_empty()).then(|| std::ffi::OsString::from_vec(kept.join(&b':')));
        undo.push((key, value));
    }
    undo
}

/// Marks every descriptor this process inherited close-on-exec, when it runs
/// from an AppImage. The runtime hands the app its keepalive pipe and its
/// mountpoint (fds 3 and 1023) without the flag, and it unmounts only once
/// every holder is gone — so a relaunched app, the server and every agent
/// kept the replaced AppImage's mount alive, measured. Nothing spawned from
/// here needs an inherited descriptor, and what Rust opens has the flag
/// already. Call before anything is spawned.
#[cfg(all(target_os = "linux", feature = "desktop"))]
pub fn appimage_cloexec() {
    if appimage().is_none() {
        return;
    }
    let Ok(fds) = std::fs::read_dir("/proc/self/fd") else {
        return;
    };
    let fds: Vec<i32> = fds.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
    for fd in fds.into_iter().filter(|fd| *fd > 2) {
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
        }
    }
}

/// Home, where this process runs inside an AppImage mount: AppRun starts the
/// app there, and a child keeping it as its cwd keeps the mount busy.
#[cfg(all(target_os = "linux", feature = "desktop"))]
pub fn appimage_safe_cwd() -> Option<PathBuf> {
    let mount = std::env::temp_dir().join(".mount_");
    let cwd = std::env::current_dir().ok()?;
    cwd.to_string_lossy()
        .starts_with(&*mount.to_string_lossy())
        .then(|| std::env::home_dir().unwrap_or_else(|| PathBuf::from("/")))
}

#[cfg(all(target_os = "linux", feature = "desktop"))]
pub(crate) fn appimage() -> Option<PathBuf> {
    let image = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty())?;
    let mount = std::env::temp_dir().join(".mount_");
    let exe = std::env::current_exe().ok()?;
    exe.to_string_lossy().starts_with(&*mount.to_string_lossy()).then(|| PathBuf::from(image))
}

fn stamp_of(path: &Path) -> Option<String> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{}.{:09}", since.as_secs(), since.subsec_nanos()))
}

/// `dray-serve`'s binary and its stamp when it started. Taken at start, since
/// once an update renames over the file Linux's `current_exe` names the
/// deleted inode rather than the path.
static STARTED_FROM: std::sync::OnceLock<(PathBuf, Option<String>)> = std::sync::OnceLock::new();

/// Whether the binary on disk has moved since `dray-serve` started: an update
/// landed and this process still runs the old code. False on the Mac's
/// server, which the app judges by the port file instead.
fn stale() -> bool {
    STARTED_FROM.get().is_some_and(|(path, then)| stamp_of(path) != *then)
}

/// How a restart exits. launchd's `KeepAlive` on a failed exit and systemd's
/// `Restart=on-failure` both bring back a non-zero exit alone, which is also
/// what keeps a stopped `dray-serve` stopped. The Mac app's agent restarts on
/// any exit.
const RESTART_CODE: i32 = if cfg!(feature = "desktop") { 0 } else { 75 };

/// Exits once no turn is running, for launchd or systemd to start the binary
/// now on disk. Asked by the app when the server it met is older than its
/// binary, and by an update. Twice is once.
async fn restart_when_idle() {
    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ASKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    tokio::spawn(async {
        while !crate::session::manager().close_if_idle().await {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
        eprintln!("[serve] restarting onto the binary now on disk");
        shut_down(RESTART_CODE).await;
    });
}

/// Runs `dray update` from beside this binary, then restarts once idle where
/// it brought a new one. Answers `"restarting"`, or `"current"` where the
/// channel had nothing newer.
#[cfg(not(feature = "desktop"))]
async fn update_server(channel: String) -> Result<&'static str, String> {
    if !install_update(&channel).await? {
        return Ok("current");
    }
    restart_when_idle().await;
    Ok("restarting")
}

/// Runs `dray update` from beside this binary, answering whether the binary on
/// disk moved. The `dray` there shipped in the same archive, so it always
/// knows `--channel`.
#[cfg(not(feature = "desktop"))]
async fn install_update(channel: &str) -> Result<bool, String> {
    // One at a time: two apps on different channels would otherwise run two
    // installers over one binary, and the slower could land the older one.
    // Queued, the second runs the `dray` the first installed, which reports
    // the newer version, and the installer keeps a newer install.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    // A client meeting the half-installed binary asks for a restart, which
    // would kill the installer and boot whatever it had written.
    let _updating = crate::idle::Updating::start();
    let dray =STARTED_FROM.get().map(|(exe, _)| exe.with_file_name("dray")).ok_or("could not find this server's binary")?;
    use tokio::io::AsyncReadExt;
    let mut child = tokio::process::Command::new(&dray)
        .args(["update", "--channel", channel])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("could not run {}: {e}", dray.display()))?;
    let mut stderr = child.stderr.take();
    let said = tokio::spawn(async move {
        let mut text = String::new();
        if let Some(stderr) = stderr.as_mut() {
            let _ = stderr.read_to_string(&mut text).await;
        }
        text
    });
    let status = match tokio::time::timeout(std::time::Duration::from_secs(300), child.wait()).await {
        Ok(status) => status.map_err(|e| format!("dray update did not finish: {e}"))?,
        // The installer is `sh` running curl under `dray`, so killing `dray`
        // alone leaves a download that could still land a binary after this
        // answered — and nothing would restart onto it. Walked while `dray`
        // is alive, or its children are reparented out of reach.
        Err(_) => {
            if let Some(root) = child.id() {
                crate::local_servers::kill_descendants(root).await;
            }
            let _ = child.kill().await;
            return Err("dray update did not finish in 5 minutes".into());
        }
    };
    if !status.success() {
        let said = said.await.unwrap_or_default();
        return Err(said.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("dray update failed").trim().to_string());
    }
    Ok(stale())
}

/// How often a Cloud bots machine asks itself whether it may update.
#[cfg(not(feature = "desktop"))]
const AUTO_UPDATE_TICK: std::time::Duration = std::time::Duration::from_secs(30);
/// Quiet ticks in a row before it may: a minute this process saw idle, so a
/// wake for a send or a sign-in is never raced. Ticks rather than idle time,
/// which counts a paused day.
#[cfg(not(feature = "desktop"))]
const AUTO_UPDATE_QUIET: u32 = 3;
/// Wall clock between reads of GitHub's releases. Unauthenticated, the API
/// allows 60 an hour from one address, shared with the installer.
#[cfg(not(feature = "desktop"))]
const AUTO_UPDATE_EVERY: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Client calls being answered now, which an auto-update never restarts under.
static IN_FLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Counts one client call for as long as it lives.
struct InFlight;

impl InFlight {
    fn new() -> Self {
        IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        InFlight
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Nothing runs and no client waits on an answer.
#[cfg(not(feature = "desktop"))]
async fn quiet_now() -> bool {
    IN_FLIGHT.load(std::sync::atomic::Ordering::SeqCst) == 0 && crate::idle::report().await.idle
}

/// The newest CLI release a server on this channel would install, the one
/// install.sh resolves. Beta takes stable ones too.
#[cfg(not(feature = "desktop"))]
async fn read_newest_release(beta: bool) -> Result<Option<semver::Version>, String> {
    let (found, failed) = crate::releases::read().await;
    match (found.newest(beta, false), failed) {
        (None, Some(e)) => Err(e),
        (newest, _) => Ok(newest.cloned()),
    }
}

/// Keeps a Cloud bots machine on the newest release of its channel. Nothing
/// else updates it: the machine is made once from the image and lives on, and
/// the app only offers its Update chip. Runs on the machine because only it
/// knows, in the moment, that no turn, task, sign-in or client call is under
/// way, and the app may be closed for days while routines run. Checks at most
/// hourly by wall clock, so the first quiet minute after a long sleep checks.
/// A local build says no release and never updates.
#[cfg(not(feature = "desktop"))]
async fn auto_update(home: PathBuf) {
    let Some(running) = option_env!("DRAY_CLI_VERSION").and_then(|v| semver::Version::parse(v).ok()) else {
        return;
    };
    let beta = !running.pre.is_empty();
    let channel = if beta { "beta" } else { "stable" };
    let mut every = tokio::time::interval(AUTO_UPDATE_TICK);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut quiet = 0;
    let mut checked: Option<std::time::SystemTime> = None;
    loop {
        every.tick().await;
        if !crate::cloud_machine::is_bot_machine(&home).await {
            continue;
        }
        quiet = if quiet_now().await { quiet + 1 } else { 0 };
        if quiet < AUTO_UPDATE_QUIET {
            continue;
        }
        if checked.is_some_and(|at| at.elapsed().is_ok_and(|d| d < AUTO_UPDATE_EVERY)) {
            continue;
        }
        checked = Some(std::time::SystemTime::now());
        let newest = match read_newest_release(beta).await {
            Ok(Some(newest)) if newest > running => newest,
            Ok(_) => continue,
            Err(e) => {
                eprintln!("[update] could not read releases: {e}");
                continue;
            }
        };
        // The read took a moment; a send may have landed in it.
        if !quiet_now().await {
            quiet = 0;
            checked = None;
            continue;
        }
        eprintln!("[update] {running} -> {newest} on {channel}, installing while idle");
        let installed = install_update(channel).await;
        match installed {
            Err(e) => eprintln!("[update] failed: {e}"),
            Ok(false) => eprintln!("[update] dray update left the binary as it was"),
            Ok(true) => {
                // The manual path waits on turns alone; this one waits on
                // everything `quiet_now` reads, a dev server included.
                loop {
                    if quiet_now().await && crate::session::manager().close_if_idle().await {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
                eprintln!("[update] installed {newest}, restarting onto it");
                shut_down(RESTART_CODE).await;
            }
        }
    }
}

/// Restarts now, stopping every running turn. After a beat, so the reply
/// reaches the app first.
#[cfg(not(feature = "desktop"))]
fn restart_now() {
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        eprintln!("[serve] restarting now, as asked");
        shut_down(RESTART_CODE).await;
    });
}

/// Ends the server and everything under it: the Remote access address file,
/// which would name a server that is gone, and every session's tree, which a
/// dev server or watcher would otherwise outlive.
///
/// Agents get 3s to exit the way a settle ends them, since pi and fx release
/// locks on a clean exit and a killed one stalls the next start. Then
/// whatever is left is killed off the process table, walked *before* the
/// agents went, so their reparented children are still named — and never off
/// the session map alone, whose locks a stuck send can hold forever.
async fn shut_down(code: i32) -> ! {
    crate::session::hold_sends();
    if beside_app() {
        crate::remote_access::stop_on_exit();
    }
    let me = std::process::id();
    let walk = move || tokio::task::spawn_blocking(move || crate::local_servers::descendants(me));
    let mut tree = walk().await.unwrap_or_default();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), crate::session::manager().stop_all()).await;
    crate::session::keep_open_replies().await;
    // Again, for whatever a send already under way started meanwhile.
    tree.extend(walk().await.unwrap_or_default());
    // ponytail: a pid that exited in those 3s could be reused; a process
    // group per agent would make this one signal.
    for pid in tree.into_iter().filter(|&p| p != me) {
        crate::platform::kill(pid);
    }
    #[cfg(all(windows, not(feature = "desktop")))]
    if code == RESTART_CODE {
        respawn();
    }
    #[cfg(all(target_os = "linux", not(feature = "desktop")))]
    if code == RESTART_CODE && RESTARTS_ITSELF.load(std::sync::atomic::Ordering::Relaxed) {
        respawn();
    }
    // `_exit`, not `process::exit`: once a phone's dictation has loaded a
    // model, ggml-metal's atexit handler aborts (lib.rs's `RunEvent::Exit`
    // says how), which would end every stop and restart as 134, not `code`.
    unsafe { libc::_exit(code) }
}

/// Named to the server [`respawn`] starts: the pid it waits out before taking
/// `serve.lock`, which the old one holds until it is gone.
#[cfg(any(windows, target_os = "linux"))]
const RESTART_AFTER: &str = "DRAY_RESTART_AFTER";

/// A server [`dray_proto::SELF_RESTART_ENV`] marked: Linux with no systemd.
#[cfg(target_os = "linux")]
static RESTARTS_ITSELF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Where nothing brings back a server that exits [`RESTART_CODE`] — Windows,
/// and Linux with no systemd — it starts its own successor, with the arguments
/// it was given (a login `Run` command's `--log` and `--env` among them), its
/// output where this one's went, and no window. Started after the tree is
/// killed, or it would be killed with it.
#[cfg(all(any(windows, target_os = "linux"), not(feature = "desktop")))]
fn respawn() {
    #[cfg(windows)]
    let Ok(exe) = std::env::current_exe() else { return };
    // The path taken at start: once an update renamed a new binary over it,
    // Linux's `current_exe` names the deleted old one.
    #[cfg(target_os = "linux")]
    let Some(exe) = STARTED_FROM.get().map(|(exe, _)| exe.clone()) else { return };
    let mut command = std::process::Command::new(exe);
    command
        .args(std::env::args_os().skip(1))
        .env(RESTART_AFTER, std::process::id().to_string())
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(crate::platform::CREATE_NO_WINDOW | 0x0000_0200); // CREATE_NEW_PROCESS_GROUP
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        command.env(dray_proto::SELF_RESTART_ENV, "1").process_group(0);
    }
    if let Err(e) = command.spawn() {
        eprintln!("[serve] could not start the next server: {e}");
    }
}

/// Waits for the server this one replaces to exit, up to 30s, then forgets
/// its pid so no agent inherits the variable.
#[cfg(any(windows, target_os = "linux"))]
async fn wait_for_predecessor() {
    let Some(pid) = std::env::var(RESTART_AFTER).ok().and_then(|p| p.parse::<u32>().ok()) else { return };
    std::env::remove_var(RESTART_AFTER);
    for _ in 0..300 {
        if !crate::platform::pid_alive(pid) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// Removes the browser profiles of deleted and settled sessions, the backlog
/// from before settle removed them itself. Temporary: drop it once releases
/// that settle without cleaning up are gone (#482).
///
/// An empty index sweeps nothing, since a missing file reads as no sessions
/// and would take every profile.
async fn sweep_browser_profiles() {
    let Ok(index) = store::read_index().await else { return };
    if index.is_empty() {
        return;
    }
    let live: HashSet<String> =
        index.into_iter().filter(|item| !item.archived).map(|item| item.session_id).collect();
    // Awaited, so nothing is served while the sweep judges against `live`: a
    // session made or unsettled meanwhile would lose a profile it just opened.
    // Only the renames are waited on; the removals run on.
    let _ = tokio::task::spawn_blocking(move || {
        #[cfg(feature = "cef")]
        crate::cef::automation::sweep_profiles(&live);
        crate::headless::automation::sweep_profiles(&live);
    })
    .await;
}

/// What every server does before it listens: refuse a home another Dray
/// holds, reset what no child survived, and serve the orchestration socket.
async fn start_core(sink: Sink) -> Result<PathBuf> {
    crate::SERVER.store(true, std::sync::atomic::Ordering::Relaxed);
    // Two processes on one home reset each other's sessions at start, take
    // each other's socket and rewrite one index whole, each over the other.
    // A socket that answers is a Dray already living here.
    let home = store::get_home_app_dir().await?;
    #[cfg(any(windows, target_os = "linux"))]
    wait_for_predecessor().await;
    // Held for the life of the process. The socket check below alone lets
    // two servers starting at once both pass it, since neither has bound yet.
    let held = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(home.join("serve.lock"))
        .context("could not open serve.lock")?;
    if held.try_lock().is_err() {
        anyhow::bail!("a Dray server is already running on {}", home.display());
    }
    std::mem::forget(held);
    let socket = home.join(dray_proto::SOCKET_NAME);
    #[cfg(unix)]
    let answers = std::os::unix::net::UnixStream::connect(&socket).is_ok();
    // Opening a pipe instance is connecting to it, as a client would.
    #[cfg(windows)]
    // Every instance busy is a server just as surely as one answering.
    let answers = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dray_proto::pipe_name(&socket.to_string_lossy()))
    {
        Ok(_) => true,
        Err(e) => e.raw_os_error() == Some(231), // ERROR_PIPE_BUSY
    };
    if answers {
        anyhow::bail!(
            "a Dray is already running on {} ({} answers). Quit it, or start \
             dray-serve with DRAY_HOME set to a directory of its own.",
            home.display(),
            socket.display()
        );
    }

    // Only on a task's own sandbox: elsewhere a turn is mostly ended by the
    // reader quitting, which is no failure to report.
    match store::reset_in_progress_sessions(crate::cloud_machine::is_task_machine().await).await {
        Ok(cut) => crate::session::close_cut_off(cut, &sink).await,
        Err(e) => eprintln!("[status reset err] {e}"),
    }
    crate::session::strand_saved_queues(&sink).await;
    if let Err(e) = store::backfill_removed_worktrees().await {
        eprintln!("[worktree backfill err] {e}");
    }
    if let Err(e) = crate::bots::transfer::resume(&sink).await {
        eprintln!("[bot move] {e:#}");
    }
    sweep_browser_profiles().await;
    crate::auto_continue::rearm(&sink).await;

    crate::remote_asks::forget_unanswered().await;
    crate::secrets::start(sink.clone()).await;
    crate::questions::init().await;
    tokio::spawn(crate::remote_reports::run(sink.clone()));
    tokio::spawn(crate::remote_asks::run(sink.clone()));
    tokio::spawn(crate::stalls::run(sink.clone()));
    tokio::spawn(crate::held_flags::run(sink.clone()));
    tokio::spawn(crate::routines::run(sink.clone()));
    tokio::spawn(crate::byo_boat::watch(sink.clone()));
    crate::org_link::keep_alive(sink.clone());
    if dray_proto::REMOTE_MCP {
        tokio::spawn(crate::mcp::link::run(sink.clone()));
    }
    tokio::spawn(crate::analytics::read_cli_failures());
    tokio::spawn(crate::analytics::flush_local_turns());
    tokio::spawn(crate::bots::compact::run(sink.clone()));
    tokio::spawn(crate::bots::audit::run(sink.clone()));
    tokio::spawn(crate::harness::opencode::service::run());
    tokio::spawn(crate::heap::keep_trimmed());
    // Agents this server spawns reach it through `dray`, so it serves the
    // socket the desktop app does — under `DRAY_HOME` where that is set.
    tokio::spawn(async move {
        if let Err(e) = crate::orchestration::serve(sink).await {
            eprintln!("[orchestration err] {e:#}");
        }
    });
    Ok(home)
}

/// What every client of this process hears: each event the core emits, and
/// [`Live`] beside it for a client that connects later. Both servers,
/// `dray-serve` and the Mac's `dray --serve`, build their `Sink` on [`HUB`].
#[derive(Clone)]
pub struct Hub {
    events: broadcast::Sender<Event>,
    /// Terminal output, by terminal id, apart from `events`: a connection
    /// forwards only the terminals it opened (#1988). Broadcast whole, a
    /// `seq` flood in one terminal held every client's webview at full CPU
    /// throwing it away, and could push a client past `EVENT_BACKLOG`.
    terminals: broadcast::Sender<Arc<TerminalChunk>>,
    live: Arc<Mutex<Live>>,
}

/// One event as every client is sent it.
#[derive(Clone, Debug)]
struct Event {
    frame: Utf8Bytes,
    /// A streamed word, which a client that draws none is not sent.
    delta: bool,
    /// The chat that alone draws it, for a client that said which are open.
    chat: Option<Arc<str>>,
    /// No event at all but one client's word on which chats it has open.
    opened: Option<Arc<Opened>>,
    /// The frame deflated by the first client to ask for it so, for the rest
    /// to send as it is.
    packed: Arc<OnceLock<Message>>,
}

/// A client's `set_open_chats`, put in the stream of events so it takes effect
/// at one point in it: what the chats missed goes out there, and every later
/// event of theirs after it.
#[derive(Debug)]
struct Opened {
    connection: u64,
    chats: HashSet<String>,
    missed: Vec<Event>,
}

impl From<String> for Event {
    fn from(frame: String) -> Self {
        Self { frame: frame.into(), delta: false, chat: None, opened: None, packed: Default::default() }
    }
}

impl Event {
    fn message(&self, deflate: bool) -> Message {
        if !deflate || self.frame.len() < DEFLATE_FLOOR {
            return Message::Text(self.frame.clone());
        }
        self.packed.get_or_init(|| frame_out(self.frame.clone(), true)).clone()
    }
}

/// Whether an event is one of a reply's streamed words. The committed event
/// carries the same text, so a client without them misses nothing.
fn is_delta(event: &str, payload: &Value) -> bool {
    event == "agent_event" && payload["payload"]["type"] == "delta"
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            events: broadcast::channel(EVENT_BACKLOG).0,
            terminals: broadcast::channel(TERMINAL_BACKLOG).0,
            live: Default::default(),
        }
    }
}

impl Hub {
    pub fn publish(&self, event: &str, payload: &Value) {
        // Never noted or held for a later client: a terminal is joined by
        // `terminal_open`, which answers its own replay.
        if event == "terminal_output" {
            if self.terminals.receiver_count() > 0 {
                let start = payload["start"].as_u64().unwrap_or_default();
                let len = payload["data"].as_str().map_or(0, str::len) as u64;
                let _ = self.terminals.send(Arc::new(TerminalChunk {
                    id: payload["terminal"].as_str().unwrap_or_default().to_string(),
                    end: start + len,
                    frame: event_frame(event, payload),
                }));
            }
            return;
        }
        // Noted and sent under one lock, which is what lets a connecting
        // client take a snapshot and subscribe with nothing falling between
        // the two or landing in both.
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        live.note(event, payload);
        live.tails.note(event, payload);
        crate::stalls::poke(event, payload);
        // No receivers is ordinary — nobody connected, or the app not
        // serving — and the frame would be built for nobody.
        if self.events.receiver_count() > 0 {
            let _ = self.events.send(outgoing_event(event, payload));
        }
    }

    /// Has `connection` sent what only an open chat draws for `chats` alone,
    /// `fresh` naming those it did not have open before.
    fn open_chats(&self, connection: u64, chats: HashSet<String>, fresh: &[String]) {
        // Under the lock events are sent with, so each is either in what the
        // chats missed or behind it.
        let live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        let missed = fresh.iter().flat_map(|id| live.tails.of(id)).map(|e| outgoing_event("agent_event", e)).collect();
        let opened = Arc::new(Opened { connection, chats, missed });
        let _ = self.events.send(Event { opened: Some(opened), ..String::new().into() });
    }
}

/// An event as it is broadcast, marked for the clients that are not sent it.
fn outgoing_event(event: &str, payload: &Value) -> Event {
    Event {
        delta: is_delta(event, payload),
        chat: drawn_only_open(event, payload).map(Arc::from),
        ..event_frame(event, payload).into()
    }
}

/// `{"event":…,"payload":…}`, serialized off the borrowed payload: `json!`
/// cloned the whole tree to wrap it.
fn event_frame(event: &str, payload: &Value) -> String {
    #[derive(Serialize)]
    struct Frame<'a> {
        event: &'a str,
        payload: &'a Value,
    }
    serde_json::to_string(&Frame { event, payload }).unwrap_or_default()
}

/// Every server's hub, a static because Remote access serves it from a
/// second listener that comes and goes with the setting, and `live_state`
/// reads it from the command table.
pub static HUB: std::sync::LazyLock<Hub> = std::sync::LazyLock::new(Hub::default);

/// The permission and question cards open now, every session's, as
/// `agent_event` payloads. What an MCP assistant reads to learn a session is
/// blocked on the user, since nothing can be pushed to it.
pub fn open_asks() -> Vec<Value> {
    HUB.live.lock().unwrap_or_else(|e| e.into_inner()).asks.clone()
}

/// Logs a failed accept and waits before the next. Whatever failed it, no free
/// file handle say, is still so at once after, and trying again takes a core.
pub(crate) async fn accept_failed(what: &str, e: &std::io::Error) {
    eprintln!("[{what} accept err] {e}");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
}

/// Serves `listener` until the future is dropped, which also drops every
/// connection it accepted — how the desktop app turns serving off.
/// `tunnel_file` holds the address whose origin is let through. `hosts` lets a
/// client offer itself as [`host_call`]'s answerer: the Mac server's own
/// listener alone, so a Mac reaching it through the tunnel is never handed
/// this Mac's browser.
pub async fn listen(
    listener: TcpListener,
    hub: Hub,
    sink: Sink,
    token: Arc<str>,
    tunnel_file: Arc<Path>,
    hosts: bool,
) -> Result<()> {
    let mut connections = tokio::task::JoinSet::new();
    loop {
        let (stream, peer) = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(accepted) => accepted,
                Err(e) => {
                    accept_failed("serve", &e).await;
                    continue;
                }
            },
            // Reaps finished connections, so the set holds live ones alone.
            Some(_) = connections.join_next() => continue,
        };
        // The welcome and `live_state` go out as two small writes, and Nagle
        // held the second for the client's delayed ACK: 40ms on every connect.
        let _ = stream.set_nodelay(true);
        let (sink, hub, token, tunnel_file) = (sink.clone(), hub.clone(), token.clone(), tunnel_file.clone());
        connections.spawn(async move {
            let mut stream = stream;
            let mut wait = ADMIT;
            // A `/file` answer can hand its connection back for the next
            // request, which may be any route.
            loop {
                // Bounded like the rest of what comes before the token: `peek`
                // waits for a first byte, so a connect that sends nothing held
                // its task and its socket until the peer went away.
                let first = tokio::time::timeout(wait, request_line(&stream)).await.ok().flatten();
                let served = match first {
                    Some(line) if relayed(&line) => relay_http(stream, &token).await,
                    Some(line) if line.starts_with("GET /file?") => file(stream, &token).await,
                    Some(line) if line.starts_with("POST /upload?") => upload(stream, &token).await.map(|()| None),
                    // The browser back from drayhq.com: no token, since the
                    // sign-in's own state is what it must match.
                    Some(line) if line.starts_with("GET /auth/callback?") => {
                        auth_callback(stream, sink.clone()).await.map(|()| None)
                    }
                    Some(_) => connection(stream, sink.clone(), hub.clone(), &token, &tunnel_file, hosts).await.map(|()| None),
                    None => Ok(None),
                };
                match served {
                    Ok(Some(kept)) => {
                        stream = kept;
                        wait = KEEP_ALIVE;
                    }
                    Ok(None) => return,
                    Err(e) => {
                        eprintln!("[serve conn {peer}] {e:#}");
                        return;
                    }
                }
            }
        });
    }
}

/// The server's token, written where only this account can read it.
///
/// Localhost is not a boundary the way `dray.sock` is: the socket sits in a
/// `0700` directory, but a TCP port on `127.0.0.1` is open to every account on
/// the machine, and a VPS is often shared. The file is `0600` from its create.
pub async fn mint_token() -> Result<(String, PathBuf)> {
    let path = store::get_home_app_dir().await?.join("serve-token");
    let token = token_at(&path)?;
    Ok((token, path))
}

/// The token already in `path`, or a fresh one where it is missing or not one
/// this server wrote. Kept across starts: the server runs as a service that
/// restarts on reboot, update and crash, and a per-start token broke every
/// saved server each time. Deleting the file is how a reader rotates it.
/// Written back either way, so the file is `0600` whatever it was left at.
fn token_at(path: &Path) -> Result<String> {
    let kept = std::fs::read_to_string(path)
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()));
    let token = kept.unwrap_or_else(|| {
        format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
    });
    store::write_private_atomic(path, token.as_bytes())
        .with_context(|| format!("could not write {}", path.display()))?;
    Ok(token)
}

/// Whether a browser `Origin` names this machine. Any page can open a
/// WebSocket to localhost, so without this check a website the reader has
/// open could try tokens against the port. No `Origin` at all is a client
/// that is not a browser, which the token alone answers for.
fn local_origin(origin: &str) -> bool {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    if scheme != "http" && scheme != "https" {
        return false;
    }
    let host = if let Some(v6) = rest.strip_prefix('[') {
        v6.split(']').next().unwrap_or_default()
    } else {
        rest.split([':', '/']).next().unwrap_or_default()
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// Whether `origin` is the Remote access address. A page there can only be
/// one this server answered, since the route forwards nowhere else, and a
/// phone's WebSocket names it as the origin it connected to. Read per
/// handshake, since Remote access comes and goes.
fn tunnel_origin(origin: &str, tunnel_file: &Path) -> bool {
    std::fs::read_to_string(tunnel_file).is_ok_and(|url| {
        let url = url.trim();
        !url.is_empty() && origin.trim_end_matches('/') == url.trim_end_matches('/')
    })
}

/// Equal-time compare, so the token cannot be read back a byte at a time off
/// how quickly a wrong one is refused.
fn same_token(given: &str, token: &str) -> bool {
    given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

/// Who this server is, the same however it was reached: a phone pairing it
/// directly and reaching it through a Mac that shares it (#1404) holds the
/// token itself, so hashing that matches the two. One-way, so the welcome
/// that carries it through a relay gives the token to no one.
pub fn server_id(token: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(format!("dray-server\0{token}"))[..8].iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Deserialize)]
struct Hello {
    v: u32,
    #[serde(default)]
    token: String,
    #[serde(default)]
    host: Option<HostOffer>,
    /// `"island"` from Dray Island, which [`island_used`] counts by.
    #[serde(default)]
    client: Option<String>,
    /// The client reports the sessions it starts here itself — the reader's
    /// app on another machine — so this server must not count them too.
    #[serde(default)]
    counts: bool,
    /// The client inflates binary frames: see [`frame_out`].
    #[serde(default)]
    deflate: bool,
    /// `false` from a client that draws no streamed words (the phones, Dray
    /// Island, another server), which are then not sent: they are most of what
    /// a running turn puts on the wire. Said by no client from before it, so
    /// absent means they are wanted.
    #[serde(default = "wanted")]
    deltas: bool,
    /// This socket carries one connection to a port on this machine, rather
    /// than being a client: see [`pipe`].
    #[serde(default)]
    forward: Option<u16>,
    /// A machine this server shares, by id: the socket is that machine's,
    /// relayed through here. See [`relay`].
    #[serde(default)]
    via: Option<String>,
}

fn wanted() -> bool {
    true
}

/// What the app can answer when it connects as the host.
#[derive(Deserialize)]
struct HostOffer {
    #[serde(default)]
    browser: bool,
}

/// The app connected to its own server, and the calls waiting on it.
struct Host {
    connection: u64,
    browser: bool,
    frames: mpsc::UnboundedSender<String>,
    waiting: HashMap<u64, tokio::sync::oneshot::Sender<Result<Value, Value>>>,
}

/// Every connection that offered to host, oldest first; the newest answers.
///
/// A list, not one slot, because connections can close out of order: an app
/// relaunching, or a stalled connect finishing after its retry. With one slot
/// the last to close emptied it while an app was still connected, so for the
/// rest of that app's run `dray machine` edits landed in `servers.json` and its
/// reload reached nobody: machines added never showed, nor their tasks (#1629).
#[derive(Default)]
struct Hosts(Vec<Host>);

impl Hosts {
    fn current(&mut self) -> Option<&mut Host> {
        self.0.last_mut()
    }

    fn offer(&mut self, host: Host) {
        self.0.push(host);
    }

    /// Drops `connection`'s offer, answering every call waiting on it.
    fn leave(&mut self, connection: u64) -> Left {
        let Some(at) = self.0.iter().position(|h| h.connection == connection) else { return Left::Unseen };
        let was_current = at + 1 == self.0.len();
        self.0.remove(at);
        match (was_current, self.0.is_empty()) {
            (false, _) => Left::Unseen,
            (true, false) => Left::HandedOn,
            (true, true) => Left::NoHost,
        }
    }
}

/// What a connection closing did to who hosts.
#[derive(Debug, PartialEq)]
enum Left {
    /// Nothing anyone sees: it was not answering.
    Unseen,
    /// An earlier connection, still open, answers now.
    HandedOn,
    NoHost,
}

static HOSTS: Mutex<Hosts> = Mutex::new(Hosts(Vec::new()));
static NEXT_CALL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn host_list() -> std::sync::MutexGuard<'static, Hosts> {
    HOSTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the connected app runs browser steps itself.
pub fn host_browser() -> bool {
    host_list().current().is_some_and(|h| h.browser)
}

/// Asks the app connected as host. `None` where no app is connected; an app
/// that leaves mid-call answers an error, since the step may have half run.
pub async fn host_call(cmd: &str, args: Value) -> Option<Result<Value, Value>> {
    let answer = {
        let mut hosts = host_list();
        let host = hosts.current()?;
        let call = NEXT_CALL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = tokio::sync::oneshot::channel();
        host.waiting.insert(call, tx);
        host.frames.send(json!({ "call": call, "cmd": cmd, "args": args }).to_string()).ok()?;
        rx
    };
    Some(answer.await.unwrap_or_else(|_| Err(json!("The Dray app closed before it answered."))))
}

/// The first frame's verdict: `None` admits the client. A version mismatch
/// names which side is behind, since the cure is opposite.
fn judge_hello(raw: &str, token: &str) -> Option<String> {
    let Ok(hello) = serde_json::from_str::<Hello>(raw) else {
        return Some(format!(
            "the first frame must be {{\"v\":{PROTOCOL},\"token\":\"…\"}}"
        ));
    };
    if hello.v != PROTOCOL {
        let cure = if hello.v < PROTOCOL {
            "update the Dray app"
        } else {
            "update dray-serve"
        };
        return Some(format!(
            "this client speaks serve protocol v{}, the server speaks v{PROTOCOL} — {cure}",
            hello.v
        ));
    }
    if !same_token(&hello.token, token) {
        return Some(WRONG_TOKEN.to_string());
    }
    None
}

/// The calls a client may cancel: reads alone, since aborting a write between
/// two awaits could leave it half done. A cancel names a call the client has
/// already answered itself, so the server sends nothing back. A server from
/// before cancels logs the frame as unreadable and answers the call as usual.
const CANCELLABLE: &[&str] = &["get_session_by_id", "get_session_page"];

#[derive(Deserialize)]
struct Call {
    id: Value,
    cmd: String,
    #[serde(default)]
    args: Value,
}

/// The terminal a `terminal_open`, `terminal_ack`, `terminal_unwatch` or
/// `terminal_close` names, as terminal.rs keys it.
fn terminal_watch(call: &Call) -> Option<String> {
    if !matches!(call.cmd.as_str(), "terminal_open" | "terminal_close" | "terminal_ack" | "terminal_unwatch") {
        return None;
    }
    let session = call.args["sessionId"].as_str()?;
    let n = call.args["n"].as_u64().unwrap_or(1) as u32;
    Some(crate::terminal::key(session, call.args["home"].as_bool().unwrap_or(false), n))
}

/// What lives in this process's memory and in no log, sent to every client as
/// it connects: open questions and permission requests, and each session's
/// background tasks. Status needs no copy here — every change is written to
/// the index, which a reconnecting client re-reads.
///
/// The retire rules are the frontend's own, so a client seeing this snapshot
/// draws what one connected the whole time would have: a decision answers its
/// request, and a turn that is over with no task left to ask strands the rest.
#[derive(Default)]
struct Live {
    asks: Vec<Value>,
    tasks: HashMap<String, Value>,
    running: HashSet<String>,
    queued: HashMap<String, Value>,
    /// Each session's last non-empty `session_serving`, which no event repeats.
    serving: HashMap<String, Value>,
    /// The boat sandboxes about to stop, which only the app reads timers for.
    boat: Value,
    /// Each bot's "Waiting on you" card, by bot id, as last judged here.
    stalls: std::collections::BTreeMap<String, Value>,
    /// Each session's latest `prompt_suggestion`, until its next turn opens.
    suggestions: HashMap<String, Value>,
    /// What a client opening a chat is sent, which no snapshot carries.
    tails: Tails,
}

impl Live {
    fn note(&mut self, event: &str, payload: &Value) {
        let session = payload["sessionId"].as_str().unwrap_or_default().to_string();
        match (event, payload["payload"]["type"].as_str()) {
            ("agent_event", Some("permission_requested" | "questions_asked")) => {
                self.asks.push(payload.clone());
            }
            ("agent_event", Some("permission_decided")) => {
                let id = &payload["payload"]["requestId"];
                self.asks
                    .retain(|a| !(a["sessionId"] == session.as_str() && &a["payload"]["requestId"] == id));
            }
            ("agent_event", Some("background_tasks_changed")) => {
                // A moved set voids the verdict, on clients and here alike.
                self.serving.remove(&session);
                if payload["payload"]["tasks"].as_array().is_some_and(|t| t.is_empty()) {
                    self.tasks.remove(&session);
                    self.strand(&session);
                } else {
                    self.tasks.insert(session, payload.clone());
                }
            }
            ("queue_changed", _) => {
                if payload["queued"].as_array().is_some_and(|q| q.is_empty()) {
                    self.queued.remove(&session);
                } else {
                    self.queued.insert(session, payload.clone());
                }
            }
            ("session_serving", _) => {
                if payload["ports"].as_array().is_some_and(|p| p.is_empty()) {
                    self.serving.remove(&session);
                } else {
                    self.serving.insert(session, payload.clone());
                }
            }
            ("boat_alerts", _) => self.boat = payload["alerts"].clone(),
            ("bot_stalls_changed", _) => {
                let bot = payload["botId"].as_str().unwrap_or_default().to_string();
                // `tasks` leaves set-aside ones out, which `lastKnown` may still name.
                let bare = payload["rows"].as_array().is_some_and(|r| r.is_empty()) && payload["tasks"] == 0;
                if bare && payload["lastKnown"].is_null() {
                    self.stalls.remove(&bot);
                } else {
                    self.stalls.insert(bot, payload.clone());
                }
            }
            ("prompt_suggestion", _) => {
                self.suggestions.insert(session, payload.clone());
            }
            ("prompt_suggestions_changed", _) => {
                if payload == &Value::Bool(false) {
                    self.suggestions.clear();
                }
            }
            ("session_status", _) => {
                if payload["status"] == "in_progress" {
                    self.suggestions.remove(&session);
                    self.running.insert(session);
                } else {
                    self.running.remove(&session);
                    self.strand(&session);
                }
            }
            _ => {}
        }
    }

    /// Drops a session's asks once nothing could answer them: no turn running,
    /// no background task whose subagent might be the one asking.
    fn strand(&mut self, session: &str) {
        if !self.running.contains(session) && !self.tasks.contains_key(session) {
            self.asks.retain(|a| a["sessionId"] != session);
        }
    }

    fn snapshot(&self) -> String {
        json!({ "event": "live_state", "payload": self.payload() }).to_string()
    }

    fn payload(&self) -> Value {
        let tasks: Vec<&Value> = self.tasks.values().collect();
        let queued: Vec<&Value> = self.queued.values().collect();
        let serving: Vec<&Value> = self.serving.values().collect();
        // Always present, so a client tells a server that judges stalls from
        // one too old to, whose `live_state` has no such key.
        let stalls: Vec<&Value> = self.stalls.values().collect();
        // Logged cards, so apart from `asks`, which a client merges into the
        // transcript: these are already there, and only mark who is waiting.
        let secrets = crate::secrets::open_cards();
        let suggestions: Vec<&Value> = self.suggestions.values().collect();
        // Kept on disk, so read here rather than noted off events.
        let questions = crate::questions::all();
        let in_view = crate::questions::in_view();
        json!({
            "asks": self.asks, "tasks": tasks, "queued": queued, "serving": serving, "boat": self.boat, "stalls": stalls,
            "secrets": secrets, "suggestions": suggestions, "questions": questions, "questionsInView": in_view,
            "vault": crate::vault::status(),
        })
    }

    fn flags(&self) -> LiveFlags {
        let ids = |m: &HashMap<String, Value>| m.keys().cloned().collect();
        LiveFlags {
            asking: self.asks
                .iter()
                .filter_map(|a| a["sessionId"].as_str().map(String::from))
                .chain(crate::secrets::asking())
                .collect(),
            tasks: ids(&self.tasks),
            serving: ids(&self.serving),
            queued: ids(&self.queued),
        }
    }
}

/// Which sessions are behind a card, hold background tasks, or hold only
/// servers: what a client reads off `live_state` and the events after it, read
/// here by the stall judge so it sees exactly what a client would.
#[derive(Default)]
pub struct LiveFlags {
    pub asking: HashSet<String>,
    pub tasks: HashSet<String>,
    pub serving: HashSet<String>,
    pub queued: HashSet<String>,
}

pub fn live_flags() -> LiveFlags {
    HUB.live.lock().unwrap_or_else(|e| e.into_inner()).flags()
}

/// Every bot's card here, for `bot_stalls`.
fn live_stalls() -> Vec<Value> {
    HUB.live.lock().unwrap_or_else(|e| e.into_inner()).stalls.values().cloned().collect()
}

/// The request's first line, read without consuming it so the WebSocket
/// handshake still sees the whole request. `None` for a client that sent
/// nothing usable within a few seconds.
async fn request_line(stream: &TcpStream) -> Option<String> {
    let mut buf = [0u8; 2048];
    for _ in 0..300 {
        let n = stream.peek(&mut buf).await.ok()?;
        if n == 0 {
            return None;
        }
        if let Some(end) = buf[..n].windows(2).position(|w| w == b"\r\n") {
            return Some(String::from_utf8_lossy(&buf[..end]).into_owned());
        }
        if n == buf.len() {
            return None;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    None
}

/// Passes bytes between an admitted socket and a TCP connection until either
/// ends. The two directions run side by side, or a peer sending a large body
/// before it reads could stall against one sending a large answer.
// ponytail: either side's EOF ends both directions, where a half-closed TCP
// connection could still be answered. Browsers don't half-close.
pub async fn pipe<W, R, E>(mut write: W, mut read: R, tcp: TcpStream)
where
    W: futures_util::Sink<Message> + Unpin,
    R: futures_util::Stream<Item = Result<Message, E>> + Unpin,
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (mut from_tcp, mut to_tcp) = tcp.into_split();
    let outbound = async {
        let mut chunk = vec![0; 64 * 1024];
        let mut ping = tokio::time::interval(PIPE_PING);
        loop {
            let frame = tokio::select! {
                read = from_tcp.read(&mut chunk) => match read {
                    Ok(n) if n > 0 => Message::binary(chunk[..n].to_vec()),
                    _ => break,
                },
                _ = ping.tick() => Message::Ping(Default::default()),
            };
            // Bounded, since nothing else ends a pipe stuck writing both ways: a
            // reader blocked on TCP is not listening for the silence. A page that
            // pauses a large answer this long loses the connection and asks again.
            if !matches!(tokio::time::timeout(PIPE_SILENCE, write.send(frame)).await, Ok(Ok(()))) {
                return;
            }
        }
        write.close().await.ok();
    };
    let inbound = async {
        while let Ok(Some(Ok(frame))) = tokio::time::timeout(PIPE_SILENCE, read.next()).await {
            match frame {
                Message::Binary(bytes) => {
                    if to_tcp.write_all(&bytes).await.is_err() {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    };
    tokio::select! {
        _ = outbound => {}
        _ = inbound => {}
    }
}

/// Passes one client's socket to a machine this server shares (#847), frames
/// untouched both ways, so the machine's welcome, events and replies reach the
/// client as if it had connected there. Admitted by this server's token; the
/// machine is told its own. Only what a plain client says is passed on — never
/// `host`, nor `client` as sent, since a machine honours `island` on its local
/// listener, where an SSH forward lands — and no `via`, so a relay is one hop.
/// The client's kind goes on as one of the four analytics words alone, so a
/// phone reached through here still counts as a phone there.
async fn relay<W, R>(mut write: W, mut read: R, hello: Hello) -> Result<()>
where
    W: futures_util::Sink<Message> + Unpin,
    R: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    let mut theirs = json!({ "v": hello.v, "deflate": hello.deflate, "counts": hello.counts, "deltas": hello.deltas });
    if let Some(kind) = crate::analytics::Client::of_hello(hello.client.as_deref(), hello.counts) {
        theirs["client"] = json!(kind);
    }
    let upstream = match crate::machines::relay(hello.via.as_deref().unwrap_or_default(), theirs).await {
        Ok(upstream) => upstream,
        Err(refusal) => {
            write.send(Message::text(json!({ "err": refusal }).to_string())).await.ok();
            write.close().await.ok();
            return Ok(());
        }
    };
    let via = hello.via.unwrap_or_default();
    let (mut up_write, mut up_read) = upstream.split();
    // The client's pings are answered here, so they say nothing of the machine;
    // it is pinged from here and dropped once silent, which ends the client's
    // socket and has it reconnect.
    let mut ping = tokio::time::interval(PIPE_PING);
    let mut heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            frame = read.next() => match frame {
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(frame)) => if up_write.send(frame).await.is_err() { break },
            },
            frame = up_read.next() => {
                heard = tokio::time::Instant::now();
                match frame {
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(frame)) => if write.send(frame).await.is_err() { break },
                }
            }
            // Sharing switched off, or the machine left the list, ends the relay
            // too. The tick catches the Mac app's own list edits, which no
            // notify in this process sees.
            _ = crate::machines::SHARING_MOVED.notified() => {
                if !crate::machines::still_shared(&via).await {
                    break;
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() > PIPE_SILENCE
                    || !crate::machines::still_shared(&via).await
                    || up_write.send(Message::Ping(Default::default())).await.is_err()
                {
                    break;
                }
            }
        }
    }
    up_write.close().await.ok();
    write.close().await.ok();
    Ok(())
}

/// Whether an HTTP request line names a shared machine with `via=`.
fn relayed(line: &str) -> bool {
    let target = line.split(' ').nth(1).unwrap_or_default();
    let routed = line.starts_with("GET /file?") || line.starts_with("POST /upload?");
    routed && target.split_once('?').is_some_and(|(_, q)| form_urlencoded::parse(q.as_bytes()).any(|(k, _)| k == "via"))
}

/// `/file` or `/upload` with `via=<machine id>`: answered by that machine under
/// its own token, the HTTP half of [`relay`]. This server's token admits it,
/// as a header or `token=` in the query the way `/file` takes it. A `/file`
/// answer hands the connection back, as [`file`] does.
async fn relay_http(stream: TcpStream, token: &str) -> Result<Option<TcpStream>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let (head, reader) = read_head(stream).await?;
    let early = reader.buffer().to_vec();
    let mut stream = reader.into_inner().into_inner();
    let (route, query) = head.target.split_once('?').unwrap_or((&head.target, ""));
    let (mut given, mut via, mut rest) = (head.bearer.clone().unwrap_or_default(), String::new(), String::new());
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        match &*key {
            "token" => {
                if given.is_empty() {
                    given = value.into_owned();
                }
            }
            "via" => via = value.into_owned(),
            _ => {
                form_urlencoded::Serializer::for_suffix(&mut rest, 0).append_pair(&key, &value);
            }
        }
    }
    let refuse = |status: &str| format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    if !same_token(&given, token) {
        stream.write_all(refuse("401 Unauthorized").as_bytes()).await?;
        return Ok(None);
    }
    let Ok((base, theirs)) = crate::machines::relay_http(&via).await else {
        stream.write_all(refuse("502 Bad Gateway").as_bytes()).await?;
        return Ok(None);
    };
    let url = format!("{base}{route}?{rest}");
    // An upload's body goes out inside `send`, so its wait grows with the
    // body: 64 KiB/s at worst.
    let mut wait = PIPE_SILENCE;
    let mut request = match route {
        "/upload" => {
            let Some(length) = head.length.filter(|&l| l <= crate::attachments::MAX_UPLOAD_BYTES) else {
                stream.write_all(refuse("413 Content Too Large").as_bytes()).await?;
                return Ok(None);
            };
            // ponytail: held whole, which a phone's dictation fits; stream it
            // if a client starts relaying attachments.
            let mut body = Vec::with_capacity(length as usize);
            (&early[..]).chain(&mut stream).take(length).read_to_end(&mut body).await?;
            wait += std::time::Duration::from_secs(length / (64 * 1024));
            crate::http().post(url).body(body)
        }
        _ => crate::http().get(url),
    }
    .bearer_auth(theirs);
    if let Some(range) = &head.range {
        request = request.header(reqwest::header::RANGE, range);
    }
    // `http()` has no timeout of its own, and a body may stream for minutes,
    // so the wait is bounded per step: the answer's head, then each chunk.
    let Ok(Ok(mut response)) = tokio::time::timeout(wait, request.send()).await else {
        stream.write_all(refuse("502 Bad Gateway").as_bytes()).await?;
        return Ok(None);
    };
    let status = response.status();
    let mut reply = format!("HTTP/1.1 {} {}\r\n", status.as_u16(), status.canonical_reason().unwrap_or_default());
    for name in ["content-type", "content-length", "content-range", "accept-ranges"] {
        if let Some(value) = response.headers().get(name).and_then(|v| v.to_str().ok()) {
            reply.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    // Kept only where the length says where this answer ends.
    let promised = response.content_length();
    let keep = head.keep && route == "/file" && promised.is_some();
    reply.push_str(if keep { "\r\n" } else { "Connection: close\r\n\r\n" });
    stream.write_all(reply.as_bytes()).await?;
    let mut sent = 0;
    while let Some(chunk) = tokio::time::timeout(PIPE_SILENCE, response.chunk()).await.context("the machine stopped sending")?? {
        stream.write_all(&chunk).await?;
        sent += chunk.len() as u64;
    }
    if keep && Some(sent) == promised {
        return Ok(Some(stream));
    }
    stream.shutdown().await.ok();
    Ok(None)
}

/// An HTTP request head: its target, the bearer token if one was sent, the
/// body length it declared, the byte range it asked for, and whether the
/// connection may carry another request after this one's answer.
struct Head {
    target: String,
    bearer: Option<String>,
    length: Option<u64>,
    range: Option<String>,
    keep: bool,
}

/// Reads a request head off `stream`, bounded in size and time. The reader
/// comes back too, since it may already hold the start of a body.
async fn read_head(
    stream: TcpStream,
) -> Result<(Head, tokio::io::BufReader<tokio::io::Take<TcpStream>>)> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

    let mut reader = BufReader::new(stream.take(FILE_HEAD_LIMIT));
    let mut line = String::new();
    let (mut bearer, mut length, mut range, mut close) = (None, None, None, false);
    // The rest of the head is read too, so closing does not reset the
    // connection under a response the client has not finished reading.
    let head = async {
        reader.read_line(&mut line).await?;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).await? <= 2 {
                return Ok::<_, std::io::Error>(());
            }
            if let Some((name, value)) = header.split_once(':') {
                if name.eq_ignore_ascii_case("authorization") {
                    bearer = value.trim().strip_prefix("Bearer ").map(str::to_string);
                } else if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().ok();
                } else if name.eq_ignore_ascii_case("range") {
                    range = Some(value.trim().to_string());
                } else if name.eq_ignore_ascii_case("connection") {
                    close = value.split(',').any(|v| v.trim().eq_ignore_ascii_case("close"));
                }
            }
        }
    };
    tokio::time::timeout(ADMIT, head).await.context("request head timed out")??;
    if reader.get_ref().limit() == 0 {
        anyhow::bail!("request head over {FILE_HEAD_LIMIT} bytes");
    }
    let target = line.split(' ').nth(1).unwrap_or_default().to_string();
    // Bytes already read past the head are a body or a pipelined request,
    // which the next request's `peek` could not see.
    let keep = line.trim_end().ends_with("HTTP/1.1") && !close && reader.buffer().is_empty();
    Ok((Head { target, bearer, length, range, keep }, reader))
}

/// `GET /auth/callback?…`: where drayhq.com sends the browser once the reader
/// has signed in ([`crate::dray_account::callback`]).
async fn auth_callback(stream: TcpStream, sink: Sink) -> Result<()> {
    use tokio::io::AsyncWriteExt;

    let (head, reader) = read_head(stream).await?;
    let mut stream = reader.into_inner().into_inner();
    let query = head.target.split_once('?').map(|(_, q)| q).unwrap_or_default();
    let (status, body) = crate::dray_account::callback(&sink, query).await;
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Bad Gateway",
    };
    let reply = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(reply.as_bytes()).await?;
    stream.shutdown().await.ok();
    Ok(())
}

/// `POST /upload?name=…`: a file attached on another machine, written under
/// `attachments/uploads` so a send can name it. Answers the path it landed at.
/// Bearer token alone — nothing loads this from a URL.
async fn upload(stream: TcpStream, token: &str) -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let (head, reader) = read_head(stream).await?;
    // Whatever of the body arrived with the head sits in the reader's buffer.
    let early = reader.buffer().to_vec();
    let mut stream = reader.into_inner().into_inner();

    let query = head.target.split_once('?').map(|(_, q)| q).unwrap_or_default();
    let name = form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| *key == "name")
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default();

    let refuse = |status: &str| format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    if !same_token(head.bearer.as_deref().unwrap_or_default(), token) {
        stream.write_all(refuse("401 Unauthorized").as_bytes()).await?;
        return Ok(());
    }
    let Some(length) = head.length else {
        stream.write_all(refuse("411 Length Required").as_bytes()).await?;
        return Ok(());
    };
    if length > crate::attachments::MAX_UPLOAD_BYTES {
        stream.write_all(refuse("413 Content Too Large").as_bytes()).await?;
        return Ok(());
    }
    let Ok(path) = crate::attachments::upload_path(&name).await else {
        stream.write_all(refuse("400 Bad Request").as_bytes()).await?;
        return Ok(());
    };

    let mut out = tokio::fs::File::create(&path).await?;
    let mut body = (&early[..]).chain(&mut stream).take(length);
    // A dropped connection leaves no half a file behind to be named.
    let written = tokio::io::copy(&mut body, &mut out).await.unwrap_or(0);
    if written != length {
        let _ = tokio::fs::remove_file(&path).await;
        anyhow::bail!("upload ended at {written} of {length} bytes");
    }
    out.flush().await?;

    let path = path.to_string_lossy();
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{path}",
        path.len()
    );
    stream.write_all(reply.as_bytes()).await?;
    stream.shutdown().await.ok();
    Ok(())
}

/// `GET /file?token=…&path=…`: what `convertFileSrc` serves inside the desktop
/// app — attached images, browser recordings and screenshots — for a client
/// elsewhere. An
/// `<img>` cannot set a header, hence the token in the query; a client that
/// can sends `Authorization: Bearer …` instead and leaves it out of the URL.
///
/// Confined to those three directories, plus videos `read_file` handed out
/// and media a report waiting for its bot's server names, by
/// **canonical** path, so neither `..` nor a symlink inside one reaches
/// anything else.
///
/// Answers a `Range`, without which a video cannot seek and iOS's AVPlayer will
/// not play at all. Hands the connection back where the client may send
/// another request on it, since a player asks for range after range.
async fn file(stream: TcpStream, token: &str) -> Result<Option<TcpStream>> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

    let (head, reader) = read_head(stream).await?;
    let range = head.range.clone();
    let keep = head.keep;
    let connection = if keep { "" } else { "Connection: close\r\n" };
    let mut stream = reader.into_inner().into_inner();
    let query = head.target.split_once('?').map(|(_, q)| q).unwrap_or_default();
    // A header where the client can set one — the desktop app's proxy — so the
    // token rides no URL; the query for an `<img>` in a plain browser.
    let mut given = (head.bearer.unwrap_or_default(), String::new());
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        match &*key {
            "token" if given.0.is_empty() => given.0 = value.into_owned(),
            "path" => given.1 = value.into_owned(),
            _ => {}
        }
    }

    let refuse = |status: &str| format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    if !same_token(&given.0, token) {
        stream.write_all(refuse("401 Unauthorized").as_bytes()).await?;
        return Ok(None);
    }
    let Some(path) = servable(&given.1).await else {
        stream.write_all(refuse("404 Not Found").as_bytes()).await?;
        return Ok(None);
    };

    let mut body = tokio::fs::File::open(&path).await?;
    let len = body.metadata().await?.len();
    let kind = content_type(&path);
    let (head, sending) = match byte_span(range.as_deref(), len) {
        ByteSpan::Whole => (
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {len}\r\nAccept-Ranges: bytes\r\n{connection}\r\n"
            ),
            len,
        ),
        ByteSpan::Part(start, end) => {
            body.seek(std::io::SeekFrom::Start(start)).await?;
            let sending = end - start + 1;
            (
                format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Type: {kind}\r\nContent-Length: {sending}\r\nContent-Range: bytes {start}-{end}/{len}\r\nAccept-Ranges: bytes\r\n{connection}\r\n"
                ),
                sending,
            )
        }
        ByteSpan::Unsatisfiable => {
            let refusal = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(refusal.as_bytes()).await?;
            return Ok(None);
        }
    };
    stream.write_all(head.as_bytes()).await?;
    // A file that shrank under the read sent less than its head promised,
    // and the client can only find the end of it by the close.
    let sent = tokio::io::copy(&mut body.take(sending), &mut stream).await?;
    if keep && sent == sending {
        return Ok(Some(stream));
    }
    stream.shutdown().await.ok();
    Ok(None)
}

#[derive(Debug, PartialEq)]
enum ByteSpan {
    Whole,
    /// First and last byte, both inclusive, as the header writes them.
    Part(u64, u64),
    Unsatisfiable,
}

/// What a `Range` header asks of a file `len` bytes long. Anything but a single
/// `bytes` range answers the whole file, which HTTP allows and every client
/// here takes.
fn byte_span(range: Option<&str>, len: u64) -> ByteSpan {
    let Some((first, last)) = range.and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.split_once('-')) else {
        return ByteSpan::Whole;
    };
    let (first, last) = (first.trim(), last.trim());
    if first.is_empty() {
        return match last.parse::<u64>() {
            Ok(0) => ByteSpan::Unsatisfiable,
            Ok(_) if len == 0 => ByteSpan::Unsatisfiable,
            Ok(tail) => ByteSpan::Part(len.saturating_sub(tail), len - 1),
            Err(_) => ByteSpan::Whole,
        };
    }
    let Ok(first) = first.parse::<u64>() else { return ByteSpan::Whole };
    let last = match last {
        "" => len.saturating_sub(1),
        last => match last.parse::<u64>() {
            Ok(last) => last.min(len.saturating_sub(1)),
            Err(_) => return ByteSpan::Whole,
        },
    };
    if first >= len || first > last {
        return ByteSpan::Unsatisfiable;
    }
    ByteSpan::Part(first, last)
}

/// The canonical path where it sits inside a servable directory, else `None`
/// — absent and forbidden answer alike, so the route does not say which files
/// exist outside them.
async fn servable(path: &str) -> Option<PathBuf> {
    if let Some(real) = servable_under(&store::get_home_app_dir().await.ok()?, path).await {
        return Some(real);
    }
    let real = crate::platform::canonicalize(path).await.ok()?;
    if OPENED_VIDEOS.lock().unwrap_or_else(|e| e.into_inner()).contains(&real) {
        return Some(real);
    }
    (real.is_file() && crate::remote_reports::names_proof(&real).await).then_some(real)
}

/// Videos the Files view opened, by canonical path — the desktop app's
/// `allow_file` stated again. A video is too big to answer inline, so the
/// viewer streams it through `/file`, and nothing else would let a project
/// file through. Never shrinks, as the asset scope does not.
static OPENED_VIDEOS: std::sync::LazyLock<Mutex<HashSet<PathBuf>>> =
    std::sync::LazyLock::new(Default::default);

async fn read_file(path: &str) -> Result<files::FileBody, String> {
    let body = files::read_body(path).await?;
    if let files::FileBody::Video { path } = &body {
        OPENED_VIDEOS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(PathBuf::from(path));
    }
    Ok(body)
}

async fn servable_under(home: &std::path::Path, path: &str) -> Option<PathBuf> {
    let real = crate::platform::canonicalize(path).await.ok()?;
    let browser = home.join("browser");
    for root in [home.join("attachments"), browser.join("recordings"), browser.join("shots")] {
        if let Ok(root) = crate::platform::canonicalize(&root).await {
            if real.starts_with(&root) && real.is_file() {
                return Some(real);
            }
        }
    }
    None
}

fn content_type(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("avi") => "video/x-msvideo",
        Some("m4a") => "audio/mp4",
        _ => "application/octet-stream",
    }
}

/// A client's socket until its hello is in, ending at [`BEFORE_TOKEN`] bytes.
/// It reads one byte at a time, out of the buffer below it, so nothing past the
/// hello's own frame is taken: what a client sent behind it is still in
/// `stream` for the socket made next.
struct Admitting {
    stream: tokio::io::BufReader<TcpStream>,
    left: usize,
}

impl AsyncRead for Admitting {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut task::Context<'_>, buf: &mut ReadBuf<'_>) -> task::Poll<std::io::Result<()>> {
        if self.left == 0 {
            return task::Poll::Ready(Ok(()));
        }
        let mut one = [0];
        let mut read = ReadBuf::new(&mut one);
        task::ready!(Pin::new(&mut self.stream).poll_read(cx, &mut read))?;
        buf.put_slice(read.filled());
        self.left -= read.filled().len();
        task::Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Admitting {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut task::Context<'_>, buf: &[u8]) -> task::Poll<std::io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut task::Context<'_>) -> task::Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut task::Context<'_>) -> task::Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

async fn connection(
    stream: TcpStream,
    sink: Sink,
    hub: Hub,
    token: &str,
    tunnel_file: &Path,
    hosts: bool,
) -> Result<()> {
    let small = WebSocketConfig::default().read_buffer_size(4096).max_message_size(Some(BEFORE_TOKEN)).max_frame_size(Some(BEFORE_TOKEN));
    let admitted = tokio::time::timeout(ADMIT, async {
        let check = |req: &Request, resp: Response| {
            match req.headers().get("origin").map(|o| o.to_str().unwrap_or_default()) {
                Some(origin) if !local_origin(origin) && !tunnel_origin(origin, tunnel_file) => {
                    let mut refused = ErrorResponse::new(Some("origin not allowed".to_string()));
                    *refused.status_mut() = StatusCode::FORBIDDEN;
                    Err(refused)
                }
                _ => Ok(resp),
            }
        };
        let stream = tokio::io::BufReader::new(stream);
        let ws = tokio_tungstenite::accept_hdr_async_with_config(stream, check, Some(small)).await.context("handshake")?;
        let stream = Admitting { stream: ws.into_inner(), left: BEFORE_TOKEN };
        let mut ws = WebSocketStream::from_raw_socket(stream, Role::Server, Some(small)).await;
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    // A pong still queued here would go with `ws`.
                    ws.flush().await?;
                    return Ok(Some((ws.into_inner().stream, text.to_string())));
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                _ => return Ok::<_, anyhow::Error>(None),
            }
        }
    })
    .await
    .context("no hello in time")??;
    let Some((stream, hello)) = admitted else {
        return Ok(());
    };
    // A socket's sizes are fixed as it is made, so this one, at the defaults, is
    // new. It is read from only once the token is accepted.
    let (mut write, mut read) = WebSocketStream::from_raw_socket(stream, Role::Server, None).await.split();
    if let Some(refusal) = judge_hello(&hello, token) {
        write
            .send(Message::text(json!({ "err": refusal }).to_string()))
            .await
            .ok();
        write.close().await.ok();
        return Ok(());
    }
    if let Some(relayed) = serde_json::from_str::<Hello>(&hello).ok().filter(|h| h.via.is_some()) {
        return relay(write, read, relayed).await;
    }
    if let Some(port) = serde_json::from_str::<Hello>(&hello).ok().and_then(|h| h.forward) {
        // The app's listener takes no forwarded client.
        if !hosts && HOSTS_ON.get() == Some(&port) {
            let refusal = format!("port {port} is Dray's own");
            write.send(Message::text(json!({ "err": refusal }).to_string())).await.ok();
            write.close().await.ok();
            return Ok(());
        }
        // `localhost` rather than 127.0.0.1: every address it resolves to is
        // tried, and Vite binds `::1` alone on some machines. Any port is
        // allowed, since this token already runs shells here.
        match TcpStream::connect(("localhost", port)).await {
            Ok(tcp) => {
                write.send(Message::text(json!({ "v": PROTOCOL, "forwarding": true }).to_string())).await?;
                pipe(write, read, tcp).await;
            }
            Err(_) => {
                let refusal = format!("nothing is listening on port {port}");
                write.send(Message::text(json!({ "err": refusal }).to_string())).await.ok();
                write.close().await.ok();
            }
        }
        return Ok(());
    }
    // Subscribed only once admitted, so nothing reaches a client the token
    // has not let in — and under the lock the sink notes events with, so the
    // snapshot and the stream meet exactly.
    let (mut events, snapshot) = {
        let live = hub.live.lock().unwrap_or_else(|e| e.into_inner());
        (hub.events.subscribe(), live.snapshot())
    };
    let mut terminal_out = hub.terminals.subscribe();
    // The terminals this connection opened, which alone it is sent output of,
    // each with how far its emulator has parsed.
    let watching: Arc<Mutex<HashMap<String, Watch>>> = Default::default();
    let watched = watching.clone();
    // `release` is the CLI release this binary shipped in, which is what the
    // app compares with the newest one out. Set by release-cli.yml alone, so a
    // local build says none and is never offered an update. `dictation` is
    // whether a phone may send its recording here, so it knows to draw a mic:
    // the Tauri app's always, any other's once a model is ready (#1731), read
    // at connect. `transcription` is whether the models can be managed here,
    // ready or not. `app` is whether this is an installed app's own server, by
    // which a client picks what to measure its version against.
    let dictation = cfg!(feature = "desktop") || crate::transcription::dictation_ready().await;
    let wake = match store::get_home_app_dir().await {
        Ok(home) => crate::cloud_machine::wake_route(&home).await,
        Err(_) => None,
    };
    let welcome = json!({
        "v": PROTOCOL,
        "version": crate::about::version(),
        "release": option_env!("DRAY_CLI_VERSION"),
        "stale": stale(),
        "dictation": dictation,
        "transcription": crate::transcription::unsupported().is_none(),
        "app": beside_app(),
        // A dev build's version is whatever its checkout says, never a release.
        "dev": cfg!(debug_assertions),
        // Read by the app to tag a session it starts here, as a closed value.
        "os": std::env::consts::OS,
        // This server judges its bots' "Waiting on you" cards (`bot_stalls`).
        "stalls": true,
        // Its terminal commands take `n`: an older server ignores it, and a
        // second tab would join the first one's shell.
        "terminal_tabs": true,
        // Never `id`: every client reads a frame's `id` as a call's, and a phone's fails on a string.
        "identity": server_id(token),
        // A Dray Cloud machine's way to be woken once paused, kept by a phone for then.
        "wake": wake,
    });
    // The welcome stays text whatever was asked: a client reads it before it
    // knows whether this server understood `deflate` at all.
    let hello = serde_json::from_str::<Hello>(&hello).ok();
    let deflate = hello.as_ref().is_some_and(|h| h.deflate);
    let deltas = hello.as_ref().is_none_or(|h| h.deltas);
    write.send(Message::text(welcome.to_string())).await?;
    write.send(frame_out(snapshot, deflate)).await?;

    let connection = NEXT_CALL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // Replies come back from concurrent tasks, so one writer owns the socket.
    let (replies, mut outgoing) = mpsc::unbounded_channel::<String>();
    let behind = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fell_behind = behind.clone();
    let writer = tokio::spawn(async move {
        // `None` until the client has said, when it is sent every chat's.
        let mut open: Option<HashSet<String>> = None;
        'socket: loop {
            let frame: Event = tokio::select! {
                reply = outgoing.recv() => match reply {
                    Some(reply) => reply.into(),
                    None => break,
                },
                event = events.recv() => match event {
                    Ok(Event { opened: Some(opened), .. }) => {
                        if opened.connection != connection {
                            continue;
                        }
                        for event in opened.missed.iter().filter(|e| deltas || !e.delta) {
                            if write.send(event.message(deflate)).await.is_err() {
                                break 'socket;
                            }
                            crate::heap::sent(event.frame.len());
                        }
                        open = Some(opened.chats.clone());
                        continue;
                    }
                    Ok(event) if event.delta && !deltas => continue,
                    Ok(Event { chat: Some(chat), .. }) if open.as_ref().is_some_and(|o| !o.contains(&*chat)) => continue,
                    Ok(event) => event,
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        eprintln!("[serve] client fell {n} events behind; dropping it");
                        fell_behind.store(true, std::sync::atomic::Ordering::SeqCst);
                        break;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                chunk = terminal_out.recv() => match chunk {
                    Ok(chunk) => {
                        let mut watched = watched.lock().unwrap_or_else(|e| e.into_inner());
                        match watched.get_mut(&chunk.id) {
                            Some(watch) if chunk.end <= watch.parsed + TERMINAL_WINDOW => chunk.frame.clone().into(),
                            Some(watch) if !watch.gapped => {
                                watch.gapped = true;
                                gap_frame(&[&chunk.id]).into()
                            }
                            _ => continue,
                        }
                    }
                    // Chunks of any terminal may be among those lost.
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let mut watched = watched.lock().unwrap_or_else(|e| e.into_inner());
                        let ids: Vec<String> = watched.keys().cloned().collect();
                        if ids.is_empty() {
                            continue;
                        }
                        for watch in watched.values_mut() {
                            watch.gapped = true;
                        }
                        gap_frame(&ids.iter().map(String::as_str).collect::<Vec<_>>()).into()
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                },
            };
            if write.send(frame.message(deflate)).await.is_err() {
                break;
            }
            crate::heap::sent(frame.frame.len());
        }
        write.close().await.ok();
    });

    // Read before the filter: a remote reader's app reaches this server
    // through the tunnel or a `dray-serve` listener too, neither of them hosts.
    let counts = hello.as_ref().is_some_and(|h| h.counts);
    let client = crate::analytics::Client::of_hello(hello.as_ref().and_then(|h| h.client.as_deref()), counts);
    let hello = hello.filter(|_| hosts);
    // The local listener alone, like the host offer: the island runs on this Mac.
    let island = hello.as_ref().is_some_and(|h| h.client.as_deref() == Some("island"));
    let offer = hello.and_then(|h| h.host);
    if let Some(offer) = offer {
        host_list().offer(Host { connection, browser: offer.browser, frames: replies.clone(), waiting: HashMap::new() });
        let _ = sink.emit("host_changed", Value::Null);
        // This server writes the machine list itself while no app is
        // connected, so the copy the app read at launch may be stale (#760).
        tokio::spawn(host_call("reload_servers", Value::Null));
    }

    let gone = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // As the client last said, for what it opens next.
    let mut open = None;
    // Cancellable reads in flight on this connection, by the call's id as JSON.
    let running: Arc<Mutex<HashMap<String, tokio::task::AbortHandle>>> = Default::default();
    // Not `?`: a reset must still reach the cleanup below, or a call
    // waiting on this host waits forever.
    let mut failed = None;
    while let Some(frame) = read.next().await {
        let text = match frame {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) => break,
            Ok(_) => continue,
            Err(e) => {
                failed = Some(e);
                break;
            }
        };
        let frame: Value = serde_json::from_str(&text).unwrap_or_default();
        if frame.get("reply").is_some() {
            answered(connection, frame);
            continue;
        }
        if let Some(id) = frame.get("cancel") {
            if let Some(task) = running.lock().unwrap_or_else(|e| e.into_inner()).remove(&id.to_string()) {
                task.abort();
            }
            continue;
        }
        let call: Call = match serde_json::from_value(frame) {
            Ok(call) => call,
            Err(e) => {
                eprintln!("[serve] unreadable frame: {e}");
                continue;
            }
        };
        // Concurrently, as Tauri runs async commands: a send that spawns a
        // child must not hold a permission reply behind it.
        // Answered off the connection, which is whose word it is.
        if let Some(id) = terminal_watch(&call) {
            let mut watching = watching.lock().unwrap_or_else(|e| e.into_inner());
            match call.cmd.as_str() {
                // Before the open runs, so no chunk after its snapshot is
                // missed, and counted from where it stands: the snapshot
                // carries everything before.
                "terminal_open" => {
                    watching.insert(id.clone(), Watch { parsed: crate::terminal::end_of(&id), gapped: false });
                }
                "terminal_ack" => {
                    if let (Some(watch), Some(end)) = (watching.get_mut(&id), call.args["end"].as_u64()) {
                        watch.parsed = watch.parsed.max(end);
                    }
                    let _ = replies.send(reply(&call.id, Ok(Json::from(Value::Null))));
                    continue;
                }
                // A tab hidden a while: its client stops drawing it, so this
                // connection stops sending it, and the shell runs on.
                "terminal_unwatch" => {
                    watching.remove(&id);
                    let _ = replies.send(reply(&call.id, Ok(Json::from(Value::Null))));
                    continue;
                }
                _ => {
                    watching.remove(&id);
                }
            }
        }
        if call.cmd == "set_viewing" {
            crate::analytics::client_used(client, &call.cmd, &call.args);
            let answer = viewing(connection, call.args);
            let _ = replies.send(reply(&call.id, answer));
            continue;
        }
        if call.cmd == "set_open_chats" {
            let answer = open_chats(&hub, connection, &mut open, call.args);
            let _ = replies.send(reply(&call.id, answer));
            continue;
        }
        if call.cmd == "set_present" {
            let answer = presence(connection, call.args);
            let _ = replies.send(reply(&call.id, answer));
            continue;
        }
        if call.cmd == "viewed_elsewhere" {
            let replies = replies.clone();
            tokio::spawn(async move {
                let answer = viewed_elsewhere(connection, call.args).await;
                let _ = replies.send(reply(&call.id, answer));
            });
            continue;
        }
        // The level too, which it asks for all through a recording: one begun
        // before this server started has no start on this connection.
        if island && matches!(call.cmd.as_str(), "start_transcription" | "transcription_level") {
            *DICTATING.lock().unwrap_or_else(|e| e.into_inner()) = Some(connection);
        }
        let left = (island && call.cmd == "start_transcription").then(|| gone.clone());
        let (sink, replies) = (sink.clone(), replies.clone());
        let key = CANCELLABLE.contains(&call.cmd.as_str()).then(|| call.id.to_string());
        let tracked = key.clone().map(|key| (key, running.clone()));
        // Held across the spawn, so the task's own untracking cannot run
        // before it is tracked and leave a handle behind.
        let mut tracking = key.is_some().then(|| running.lock().unwrap_or_else(|e| e.into_inner()));
        let held = InFlight::new();
        let task = tokio::spawn(crate::analytics::CLIENT_COUNTS.scope(counts, crate::analytics::CLIENT.scope(client, async move {
            let _held = held;
            let args = tag_dictation(&call.cmd, call.args, island);
            let answer = match call.cmd.as_str() {
                "island_links" => island_links(island).await.into_reply(),
                cmd if !may_dictate(cmd, island) => Err(Json::text(format!("unknown command {cmd}"))),
                "watch_docs" => {
                    let answer = watch_docs(connection, args, sink).await;
                    // Armed after the client left, so nothing else drops it.
                    if replies.is_closed() {
                        let _ = tokio::task::spawn_blocking(move || crate::docs::unwatch_client(connection)).await;
                    }
                    answer
                }
                _ => dispatch(&call.cmd, args, sink).await,
            };
            // The cancel sent as the island left may have reached the app ahead
            // of this start, which then opened the microphone for nobody.
            if left.is_some_and(|left| left.load(std::sync::atomic::Ordering::SeqCst)) {
                close_microphone(connection);
            }
            if island && answer.is_ok() {
                island_used(&call.cmd);
            }
            if answer.is_ok() {
                crate::analytics::client_used(client, &call.cmd, &Value::Null);
            }
            // Untracked before the reply is queued, so a cancel landing now
            // finds nothing to abort rather than a reply half sent.
            if let Some((key, running)) = tracked {
                running.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
            }
            let _ = replies.send(reply(&call.id, answer));
        })));
        if let (Some(key), Some(tracking)) = (key, tracking.as_mut()) {
            tracking.insert(key, task.abort_handle());
        }
        drop(tracking);
    }
    for (_, task) in running.lock().unwrap_or_else(|e| e.into_inner()).drain() {
        task.abort();
    }

    crate::push::connection_closed(connection);
    tokio::task::spawn_blocking(move || crate::docs::unwatch_client(connection));
    // The app holds the microphone the island opened, and an island killed or
    // crashed told it nothing. One that cancelled as it quit is told twice.
    if island {
        gone.store(true, std::sync::atomic::Ordering::SeqCst);
        let behind = behind.load(std::sync::atomic::Ordering::SeqCst);
        tokio::spawn(async move {
            // Dropped by this server, so still there: it connects again and
            // goes on with the recording.
            if behind {
                tokio::time::sleep(COMES_BACK).await;
            }
            close_microphone(connection);
        });
    }
    // Dropping its waiters answers every call still out on it.
    let left = host_list().leave(connection);
    if left != Left::Unseen {
        // The island follows the app's links, so it drops them with the app.
        let _ = sink.emit("host_changed", Value::Null);
    }
    match left {
        Left::Unseen => {}
        // Edits made while the one leaving answered went to it, not this one.
        Left::HandedOn => drop(tokio::spawn(host_call("reload_servers", Value::Null))),
        // Only the app reads boat timers, so its warnings go with it rather than
        // counting down on the island past a stop nobody is watching for.
        Left::NoHost => {
            let _ = sink.emit("boat_alerts", json!({ "alerts": [] }));
        }
    }
    drop(replies);
    writer.abort();
    failed.map_or(Ok(()), |e| Err(e.into()))
}

/// The island connection that dictated last. Two islands can be open, and one
/// that has long stopped must not end the other's recording as it goes.
static DICTATING: Mutex<Option<u64>> = Mutex::new(None);

/// How long an island this server dropped has to take its recording up again.
const COMES_BACK: std::time::Duration = std::time::Duration::from_secs(5);

/// Has the app drop what the island on `connection`, which has gone, was
/// dictating. The app keeps a recording that is the window's.
fn close_microphone(connection: u64) {
    if *DICTATING.lock().unwrap_or_else(|e| e.into_inner()) == Some(connection) {
        tokio::spawn(host_call("cancel_transcription", json!({ "via": "island" })));
    }
}

/// `set_open_chats {sessions}`: the chats this client has on screen, replacing
/// any it named before. From then on it is sent streamed words, `usage_update`
/// and `model_request_started` for those alone, and for one just opened first
/// what it missed. A client that never says it is sent every chat's.
fn open_chats(hub: &Hub, connection: u64, open: &mut Option<HashSet<String>>, args: Value) -> Answer {
    #[derive(Deserialize)]
    struct Args {
        sessions: HashSet<String>,
    }
    let Args { sessions } =
        serde_json::from_value(args).map_err(|e| Json::text(format!("invalid arguments to set_open_chats: {e}")))?;
    let fresh: Vec<String> =
        sessions.iter().filter(|id| !open.as_ref().is_some_and(|o| o.contains(*id))).cloned().collect();
    hub.open_chats(connection, sessions.clone(), &fresh);
    *open = Some(sessions);
    Ok(Json::from(Value::Null))
}

/// `set_viewing {sessions}`: the chats this client's reader is looking at,
/// which hold back the phone's alerts for them (#1654). Any client may say it;
/// a relayed one reaches the machine on a connection of its own.
fn viewing(connection: u64, args: Value) -> Answer {
    #[derive(Deserialize)]
    struct Args {
        sessions: Vec<String>,
    }
    let Args { sessions } =
        serde_json::from_value(args).map_err(|e| Json::text(format!("invalid arguments to set_viewing: {e}")))?;
    crate::push::set_viewing(connection, sessions);
    Ok(Json::from(Value::Null))
}

/// `watch_docs {scope, paths}`: the files this client has open, watched until
/// it names others or leaves. Off the runtime's workers, since replacing a
/// watcher joins its thread.
async fn watch_docs(connection: u64, args: Value, sink: Sink) -> Answer {
    #[derive(Deserialize)]
    struct Args {
        scope: String,
        paths: Vec<String>,
    }
    let Args { scope, paths } =
        serde_json::from_value(args).map_err(|e| Json::text(format!("invalid arguments to watch_docs: {e}")))?;
    tokio::task::spawn_blocking(move || crate::docs::watch_docs(sink, connection, scope, paths))
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
        .into_reply()
}

/// `set_present {present}`: whether this client's reader used their computer
/// in the last two minutes, which holds every phone alert while it does. The
/// desktop app says it; a phone never does.
fn presence(connection: u64, args: Value) -> Answer {
    #[derive(Deserialize)]
    struct Args {
        present: bool,
    }
    let Args { present } =
        serde_json::from_value(args).map_err(|e| Json::text(format!("invalid arguments to set_present: {e}")))?;
    crate::push::set_present(connection, present);
    Ok(Json::from(Value::Null))
}

/// `viewed_elsewhere {sessionId}`: whether a reader on some other client is
/// looking at that chat now, so this one holds its own banner and sound.
/// Answered off the connection so the asker's own `set_viewing` never counts.
async fn viewed_elsewhere(connection: u64, args: Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Args {
        session_id: String,
    }
    let Args { session_id } =
        serde_json::from_value(args).map_err(|e| Json::text(format!("invalid arguments to viewed_elsewhere: {e}")))?;
    Ok(Json::from(Value::Bool(crate::push::viewed_elsewhere(&session_id, connection).await)))
}

/// The app's links to other machines, tokens included, for the island alone.
/// Decided off the connection rather than in [`dispatch`]: `island` is only ever
/// set on the local listener, so nothing reaching this server from another
/// machine can be handed a way into a third. No app connected is no links.
async fn island_links(island: bool) -> Result<Value, Value> {
    if !island {
        return Err(json!("unknown command island_links"));
    }
    host_call("island_links", Value::Null).await.unwrap_or_else(|| Ok(json!([])))
}

/// Whether this connection may send `cmd`, where it is a dictation command.
/// Beside a Rune app those are the island's alone.
fn may_dictate(cmd: &str, island: bool) -> bool {
    island || cfg!(feature = "desktop") || !beside_app() || !crate::transcription::HOSTED.contains(&cmd)
}

/// Dictation forwarded to the app carries `via`, set here off the hello and
/// never taken from the caller, so only the island's connection counts as the
/// island in `transcribe_audio`'s report.
fn tag_dictation(cmd: &str, args: Value, island: bool) -> Value {
    if !beside_app() || !crate::transcription::HOSTED.contains(&cmd) {
        return args;
    }
    let mut args = match args {
        Value::Object(args) => args,
        _ => serde_json::Map::new(),
    };
    args.remove("via");
    if island {
        args.insert("via".into(), json!("island"));
    }
    Value::Object(args)
}

/// What the island did, counted off its connection rather than a per-call
/// argument, and on the call succeeding. Each is also activity: somebody
/// working through the island all day with Dray's window hidden is using Dray.
fn island_used(cmd: &str) {
    let feature = match cmd {
        "island_opened" => "island_open",
        "send_msg" => "island_send",
        "respond_permission" | "answer_questions" => "island_card",
        _ => return,
    };
    crate::analytics::track("feature_used", json!({ "feature": feature }));
    crate::analytics::track_active_day();
}

/// A reply from the host, handed to the call waiting on it.
fn answered(connection: u64, frame: Value) {
    let reply = match frame.get("err") {
        Some(err) => Err(err.clone()),
        None => Ok(frame.get("ok").cloned().unwrap_or(Value::Null)),
    };
    let waiter = frame["reply"].as_u64().and_then(|call| {
        host_list().0.iter_mut().find(|h| h.connection == connection).and_then(|h| h.waiting.remove(&call))
    });
    if let Some(waiter) = waiter {
        let _ = waiter.send(reply);
    }
}

/// JSON text, serialized straight off a command's typed result. Going through
/// a `Value` tree first was most of a transcript read's CPU and its peak memory.
#[derive(Debug, PartialEq)]
struct Json(String);

impl Json {
    fn of<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<Self> {
        serde_json::to_string(value).map(Self)
    }

    /// A JSON string holding `text`, how every refusal here is worded.
    fn text(text: impl std::fmt::Display) -> Self {
        Self::from(Value::String(text.to_string()))
    }
}

impl From<Value> for Json {
    fn from(value: Value) -> Self {
        Self(serde_json::to_string(&value).unwrap_or_else(|_| "null".into()))
    }
}

/// A command's answer as the wire carries it: the value, or the error as
/// Tauri would have serialized it for a rejected `invoke`.
type Answer = Result<Json, Json>;

trait IntoReply {
    fn into_reply(self) -> Answer;
}

impl<T: Serialize, E: Serialize> IntoReply for Result<T, E> {
    fn into_reply(self) -> Answer {
        match self {
            Ok(value) => Json::of(&value).map_err(Json::text),
            Err(err) => Err(Json::of(&err).unwrap_or_else(Json::text)),
        }
    }
}

/// The reply frame. Its keys stay in the order `json!` sorted them, so the
/// envelope reads byte for byte as it did; the answer is copied once, not reparsed.
fn reply(id: &Value, answer: Answer) -> String {
    let id = Json::from(id.clone()).0;
    let (body, ok) = match answer {
        Ok(Json(body)) => (body, true),
        Err(Json(body)) => (body, false),
    };
    let mut frame = String::with_capacity(body.len() + id.len() + 16);
    if ok {
        frame.push_str("{\"id\":");
        frame.push_str(&id);
        frame.push_str(",\"ok\":");
        frame.push_str(&body);
    } else {
        frame.push_str("{\"err\":");
        frame.push_str(&body);
        frame.push_str(",\"id\":");
        frame.push_str(&id);
    }
    frame.push('}');
    frame
}

/// A bot made or deleted through one client, told to the rest, whose lists are
/// otherwise read only as they connect.
fn tell_bots<T, E>(sink: &Sink, answer: Result<T, E>) -> Result<T, E> {
    if answer.is_ok() {
        sink.emit(crate::bots::BOTS_CHANGED, ()).ok();
    }
    answer
}

/// [`tell_bots`] for the project list, which goes along.
fn tell_projects<E>(sink: &Sink, answer: Result<Vec<crate::projects::Project>, E>) -> Result<Vec<crate::projects::Project>, E> {
    if let Ok(projects) = &answer {
        sink.emit(crate::import::PROJECTS_CHANGED, projects).ok();
    }
    answer
}

/// For a command that cannot fail.
fn ok<T>(value: T) -> Result<T, ()> {
    Ok(value)
}

/// Builds an arm's future in a frame of its own and hands it back on the heap
/// (#1880). An unoptimized build gives every arm's temporaries their own stack
/// slot, so built inline the table's ~300 arms made `dispatch` a 1.2 MB frame,
/// and a forwarded create on top of it overflowed the 2 MiB worker stack.
#[inline(never)]
fn boxed<F: std::future::Future>(make: impl FnOnce() -> F) -> std::pin::Pin<Box<F>> {
    Box::pin(make())
}

/// One arm per command: its name, its arguments as `invoke` names them, the
/// call. Rust cannot read a function's parameter names back, which is why the
/// arguments are stated here a second time.
macro_rules! table {
    ($cmd:expr, $args:expr; $( $name:ident ( $($arg:ident : $ty:ty),* $(,)? ) => $call:expr ;)*) => {
        match $cmd {
            $(stringify!($name) => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                #[allow(non_camel_case_types, dead_code)]
                struct Args { $($arg: $ty),* }
                let args = if $args.is_null() { json!({}) } else { $args };
                #[allow(unused_variables)]
                let Args { $($arg),* } = serde_json::from_value(args)
                    .map_err(|e| Json::text(format!("invalid arguments to {}: {e}", $cmd)))?;
                IntoReply::into_reply(boxed(move || async move { $call }).await)
            })*
            // How a desktop-only command looks from here.
            _ => Err(Json::text(format!("unknown command {}", $cmd))),
        }
    };
}

/// Runs a change to a sign-in every window draws, and has the others read theirs
/// again once it lands.
async fn telling<T, E>(sink: Sink, change: impl std::future::Future<Output = Result<T, E>>) -> Result<T, E> {
    let done = change.await;
    if done.is_ok() {
        sink.emit(crate::byo_boat::PLUGINS_CHANGED, ()).ok();
    }
    done
}

/// Remote access, on every server: the Mac's, where it moved from the app,
/// and a `dray-serve`'s, which Settings turns on from another machine as
/// `dray server tunnel on` does on its own.
async fn dispatch_remote_access(cmd: &str, args: Value, sink: Sink) -> Answer {
    table! { cmd, args;
        get_remote_access() => ok(crate::remote_access::get_remote_access());
        set_remote_access(on: bool, tailscale: Option<bool>) => crate::remote_access::set_remote_access(sink, on, tailscale).await;
        remote_access_fix() => crate::remote_access::remote_access_fix().await;
        remote_access_token() => crate::remote_access::remote_access_token().await;
        remote_access_qr() => crate::remote_access::remote_access_qr().await;
    }
}

/// What the Mac's server answers beyond the core: the restart an update asks for.
#[cfg(feature = "desktop")]
async fn dispatch_mac(cmd: &str, args: Value, _sink: Sink) -> Answer {
    table! { cmd, args;
        restart_when_idle() => ok(restart_when_idle().await);
    }
}

/// Every core command the desktop exposes, minus the ones that act on the
/// server's own desktop: opening apps and terminals, and the pasteboard.
/// Mac-only modules are not compiled here.
async fn dispatch(cmd: &str, args: Value, sink: Sink) -> Answer {
    if !dray_proto::REMOTE_MCP && cmd.starts_with("mcp_") {
        return Err(Json::text(format!("unknown command {cmd}")));
    }
    if matches!(
        cmd,
        "get_remote_access" | "set_remote_access" | "remote_access_token" | "remote_access_qr" | "remote_access_fix"
    ) {
        return dispatch_remote_access(cmd, args, sink).await;
    }
    #[cfg(feature = "desktop")]
    if cmd == "restart_when_idle" {
        return dispatch_mac(cmd, args, sink).await;
    }
    // The recorder and model live in the app, so a client with no microphone
    // of its own — the Island — dictates through the app's.
    if beside_app() && crate::transcription::HOSTED.contains(&cmd) {
        return host_call(cmd, args).await.unwrap_or_else(|| Err(json!("Open Dray to dictate."))).into_reply();
    }
    // The Island's title opens its session in the app's window, which only the
    // app can raise, and the island opens on the session that window shows.
    if beside_app() && matches!(cmd, "show_session" | "selected_session" | "extend_boat") {
        return host_call(cmd, args).await.unwrap_or_else(|| Err(json!("Dray's window is closed."))).into_reply();
    }
    // The app's word to the island, which only this server reaches.
    if beside_app() && cmd == "boat_alerts" {
        let _ = sink.emit("boat_alerts", &args);
        return Ok(Json::from(Value::Null));
    }
    // A `dray-serve` updates itself; the Mac's server follows the app instead.
    #[cfg(not(feature = "desktop"))]
    if matches!(cmd, "update_server" | "restart_now" | "restart_when_idle") {
        return table! { cmd, args;
            update_server(channel: String) => update_server(channel).await;
            restart_now() => ok(restart_now());
            restart_when_idle() => ok(restart_when_idle().await);
        };
    }
    table! { cmd, args;
        // What a connect opens with, asked again by an app whose webview was
        // not yet listening when it connected — `dray-serve` included, which
        // an app installed after it meets as This Mac.
        live_state() => ok(HUB.live.lock().unwrap_or_else(|e| e.into_inner()).payload());
        // Whether anything runs on this machine and since when, which Dray
        // Cloud pauses an idle one by (#1800); clients say when their reader types.
        machine_idle() => ok(crate::idle::report().await);
        note_typing(session_id: String) => ok(crate::idle::note_typing(session_id));
        note_woken(brief: Option<bool>) => ok(crate::idle::note_woken(brief.unwrap_or(false)));
        // Transcription, on whatever this server holds: a phone's or a
        // desktop's upload, and the models Settings manages here (#1731).
        transcribe_upload(path: String, via: Option<String>) => crate::transcription::transcribe_upload(path, via).await;
        transcription_status() => crate::transcription::transcription_status().await;
        download_transcription_model(model_id: String) => crate::transcription::download_transcription_model(sink, model_id).await;
        cancel_transcription_download(model_id: String) => crate::transcription::cancel_transcription_download(model_id).await;
        delete_transcription_model(model_id: String) => crate::transcription::delete_transcription_model(model_id).await;
        select_transcription_language(language: String) => crate::transcription::select_transcription_language(language).await;
        select_transcription_model(model_id: Option<String>) => crate::transcription::select_transcription_model(model_id).await;
        // Sessions.
        send_msg(
            session_id: String, prompt: String, attachment_paths: Vec<String>,
            harness: Harness, model: ModelId, effort: Option<Effort>,
            permission_mode: ApprovalPolicy, fast: bool, cwd: String,
            branch: Option<String>, use_worktree: bool, worktree_name: Option<String>,
            base_ref: Option<String>, is_new_session: bool, issue_ids: Option<Vec<String>>,
            device: Option<crate::session::Device>, sent_at: Option<String>,
            reply_to: Option<crate::events::ReplyRef>, first_pick_shown: Option<bool>,
            from_draft: Option<bool>,
        ) => crate::send_msg(
            &session_id, &prompt, attachment_paths, harness, model, effort,
            permission_mode, fast, &cwd, branch.as_deref(), use_worktree,
            worktree_name.as_deref(), base_ref.as_deref(), is_new_session, issue_ids, device, sent_at, reply_to,
            first_pick_shown, from_draft, sink,
        ).await;
        // Open questions (#1937): every session's on this server, and the
        // reader putting one away for good.
        // Terminals (#1988): the shell runs here, every client draws it.
        terminal_open(session_id: String, home: bool, n: Option<u32>, rows: u16, cols: u16) => crate::terminal::terminal_open(session_id, home, n.unwrap_or(1), rows, cols, sink).await;
        terminal_write(session_id: String, home: bool, n: Option<u32>, data: String) => crate::terminal::terminal_write(session_id, home, n.unwrap_or(1), data).await;
        terminal_resize(session_id: String, home: bool, n: Option<u32>, rows: u16, cols: u16) => crate::terminal::terminal_resize(session_id, home, n.unwrap_or(1), rows, cols).await;
        terminal_close(session_id: String, home: bool, n: Option<u32>) => crate::terminal::terminal_close(session_id, home, n.unwrap_or(1), sink).await;
        open_questions() => ok(crate::questions::all());
        dismiss_question(session_id: String, id: String) => crate::questions::dismiss_question(session_id, id, sink).await;
        prewarm_session(
            harness: Harness, model: ModelId, effort: Option<Effort>,
            permission_mode: ApprovalPolicy, fast: bool, cwd: String, worktree: Option<bool>,
        ) => crate::prewarm_session(harness, model, effort, permission_mode, fast, cwd, worktree).await;
        drop_prewarm(cwd: String) => ok(crate::drop_prewarm(cwd).await);
        start_pr_session(
            session_id: String, prompt: String, harness: Harness, model: ModelId,
            effort: Option<Effort>, permission_mode: ApprovalPolicy, fast: bool, cwd: String,
            pr_head: crate::git::PrHead, pr_number: u64, bot: Option<String>,
        ) => crate::start_pr_session(
            session_id, prompt, harness, model, effort, permission_mode, fast, cwd,
            pr_head, pr_number, bot, sink,
        ).await;
        // The reader's own stop, settle and delete are noted for the task's bot
        // here, on the client wire: `dray` is how the bot does each itself.
        interrupt_session(session_id: String) => crate::bots::reader_did(
            &session_id, Some(crate::bots::Act::Stopped), &sink.clone(), crate::interrupt_session(&session_id, sink),
        ).await;
        stop_task(session_id: String, task_id: String) => crate::stop_task(&session_id, &task_id).await;
        switch_agent(
            session_id: String, harness: Harness, model: ModelId, effort: Option<Effort>,
            permission_mode: ApprovalPolicy, fast: bool,
        ) => crate::switch_agent(&session_id, harness, model, effort, permission_mode, fast, sink).await;
        cancel_queued(session_id: String) => crate::cancel_queued(&session_id, sink).await;
        respond_permission(session_id: String, request_id: String, option_id: String) =>
            crate::respond_permission(&session_id, &request_id, &option_id, sink).await;
        answer_questions(session_id: String, request_id: String, answers: HashMap<String, String>) =>
            crate::answer_questions(&session_id, &request_id, answers, sink).await;
        // A phone's alerts (#1299), through the relay.
        push_register(handle: String, tag: String, off: Option<Vec<String>>) => crate::push::push_register(handle, tag, off).await;
        push_unregister(handle: String) => crate::push::push_unregister(handle).await;
        react_to_message(session_id: String, message_id: String, emoji: String) =>
            crate::bots::react::react_to_message(session_id, message_id, emoji, sink).await;
        // The value rides this call alone and goes straight into the vault
        // or a grant. `passphrase` sets the vault's on its first save.
        answer_secret_request(
            session_id: String, request_id: String, value: Option<String>, keep: bool,
            use_saved: Option<bool>, always: Option<bool>, from: Option<String>, passphrase: Option<String>,
        ) => crate::secrets::answer_secret_request(session_id, request_id, value, keep, use_saved, always, from, passphrase, sink).await;
        // A card asking for several names, answered whole.
        answer_secret_requests(session_id: String, answers: Vec<crate::secrets::SecretReply>, passphrase: Option<String>) =>
            crate::secrets::answer_secret_requests(session_id, answers, passphrase, sink).await;
        set_secret_always(name: String, on: bool) => crate::secrets::set_secret_always(name, on, sink).await;
        list_secrets() => crate::secrets::list_secrets().await;
        save_secret(name: String, value: String, passphrase: Option<String>) =>
            crate::secrets::save_secret(name, value, passphrase, sink).await;
        delete_secret(name: String) => crate::secrets::delete_secret(name, sink).await;
        vault_status() => crate::vault::vault_status().await;
        unlock_vault(passphrase: String) => crate::secrets::unlock_vault(passphrase, sink).await;
        lock_vault() => crate::secrets::lock_vault(sink).await;
        change_vault_passphrase(old: String, new: String) => crate::secrets::change_vault_passphrase(old, new, sink).await;
        reset_vault() => crate::secrets::reset_vault(sink).await;
        // Use from another machine: the asking machine mints a key for its
        // card, the keeping machine seals the value to it, and the app
        // carries the sealed value back through `answer_secret_requests`.
        secret_delivery_key(session_id: String, request_id: String) =>
            crate::secrets::secret_delivery_key(session_id, request_id).await;
        seal_secret_for(name: String, public_key: String, asked: Option<String>) =>
            crate::secrets::seal_secret_for(name, public_key, asked).await;
        approve_issue(session_id: String, card_id: String, number: u64) =>
            crate::issues::card::approve_issue(session_id, card_id, number, sink).await;
        send_issue_to_bot(bot_id: String, issue: crate::issues::IssueRef, note: Option<String>) =>
            crate::issues::card::send_issue_to_bot(bot_id, issue, note, sink).await;
        mark_session_read(session_id: String, read: bool) => crate::mark_session_read(&session_id, read, sink).await;
        set_session_flags(session_id: String, archived: Option<bool>, pinned: Option<bool>, hidden: Option<bool>, aside: Option<bool>) =>
            crate::bots::reader_did(
                &session_id,
                (archived == Some(true)).then_some(crate::bots::Act::Settled),
                &sink.clone(),
                crate::set_session_flags(&session_id, archived, pinned, hidden, aside, sink),
            ).await;
        // Set aside on a row whose own server is down (#1050).
        held_session_flags() => ok(crate::held_flags::shown().await);
        // `bot`: the server the task's bot is on, which is shown the flag too (#1932).
        // `via`: how to reach a machine the app follows through another server.
        hold_session_flags(machine: String, session_id: String, aside: bool, pinned: Option<bool>, bot: Option<String>, via: Option<crate::held_flags::Via>) =>
            crate::held_flags::hold_and_announce(machine, session_id, aside, pinned, bot, via, sink).await;
        // A bot task's PR merged from here while its server is down (#1178).
        hold_session_settle(machine: String, session_id: String, remove_worktree: bool, bot: Option<String>, via: Option<crate::held_flags::Via>) =>
            crate::held_flags::hold_settle_and_announce(machine, session_id, remove_worktree, bot, via, sink).await;
        mirror_held_flags(source: String, held: Vec<crate::held_flags::Held>) =>
            crate::held_flags::take_mirror_and_announce(source, held, sink).await;
        unhold_session_flags(session_id: String) => crate::held_flags::unhold_and_announce(session_id, sink).await;
        release_held_flag(session_id: String, at: String) =>
            crate::held_flags::release_and_announce(session_id, at, sink).await;
        flush_held_flags(machine: String) => ok(crate::held_flags::flush_now(machine, sink).await);
        rename_session(session_id: String, title: String) => crate::rename_session(session_id, title, sink).await;
        delete_session(session_id: String) => crate::bots::reader_did(
            &session_id, Some(crate::bots::Act::Deleted), &sink.clone(), crate::delete_session(&session_id, sink),
        ).await;
        fork_session(session_id: String, fork_id: String, worktree: bool) =>
            crate::fork_session(&session_id, &fork_id, worktree, sink).await;
        session_index_item(session_id: String) => crate::session_index_item(&session_id).await;
        // Dray Cloud keeps an idle task as one file and rebuilds it on a fresh
        // machine (#1791).
        archive_session(session_id: String, path: String) => crate::archive::archive_session(session_id, path).await;
        restore_session(path: String, project_path: Option<String>) =>
            crate::archive::restore_session(path, project_path, sink).await;
        // Sessions from the reader's other agents (#2294).
        import_scan(onto: Option<crate::import::Known>) => crate::import::import_scan(onto).await;
        import_sessions(projects: Vec<String>) => crate::import::import_sessions(projects, sink).await;
        import_known() => crate::import::import_known().await;
        import_pack(projects: Vec<String>, onto: Option<crate::import::Known>) => crate::import::import_pack(projects, onto).await;
        import_read(token: String, offset: u64) => crate::import::import_read(token, offset).await;
        import_receive(token: String, offset: u64, data: String) => crate::import::import_receive(token, offset, data).await;
        import_unpack(token: String) => crate::import::import_unpack(token, sink).await;
        session_keeps_children(session_id: String) => crate::session_keeps_children(&session_id).await;
        fx_subagent_events(session_id: String, agent: String) =>
            crate::harness::fx::history::fx_subagent_events(session_id, agent).await;
        // `dray --machine` from an agent on the Mac that added this machine.
        orchestrate(
            line: String, origin: Option<String>, caller: Option<crate::orchestration::Caller>,
            sender: Option<crate::events::MessageSender>, ask: Option<String>,
        ) => ok(crate::orchestration::answer_forward(
            crate::orchestration::Forward { line, origin, caller, sender, ask }, sink,
        ).await);
        // A bot's server collecting what its tasks here said (#958).
        parent_reports(children: Vec<String>, ack: Vec<String>, forget: Option<Vec<String>>) =>
            crate::remote_reports::take(children, ack, forget.unwrap_or_default()).await;
        // A bot's server answering its task's ask for a secret: the value
        // rides this call alone and becomes a one-time grant in memory.
        secret_deliver(session_id: String, request_id: String, value: Option<String>) =>
            crate::secrets::deliver(session_id, request_id, value, sink).await;
        secret_deliver_many(session_id: String, answers: Vec<crate::secrets::Delivery>, passphrase: Option<String>) =>
            crate::secrets::deliver_many(session_id, answers, passphrase, sink).await;
        // An asking server collecting its questions' answers here (#1463).
        bot_answers(asks: Vec<String>, ack: Vec<String>, undelivered: Vec<String>) =>
            crate::remote_asks::take(asks, ack, undelivered, &sink).await;
        // A machine of this org reading its bots' memory, never writing (#1967).
        bot_memory(org: String, query: String, bots: Vec<String>, file: Option<String>, exclude: Option<String>) =>
            crate::bots::recall::answer_far(org, query, bots, file, exclude, &sink).await;
        bot_stalls() => ok(live_stalls());
        worktree_disposition(session_id: String) =>crate::worktree_disposition(&session_id).await;
        remove_session_worktree(session_id: String) => crate::remove_session_worktree(&session_id).await;
        detach_session(session_id: String) => crate::detach_session(&session_id, sink).await;
        // `null` for a task on another machine, which announces its own row.
        attach_session(session_id: String, bot: String) => crate::orchestration::attach_to_bot(&session_id, &bot, &sink).await.map(|a| match a { crate::orchestration::Attached::Here(item) => Some(item), crate::orchestration::Attached::There(_) => None }).map_err(crate::Fail::from);
        set_auto_continue(session_id: String, on: bool) => crate::auto_continue::set_auto_continue(session_id, on, sink).await;
        list_session_index_items(archived: bool) => store::list_session_index_items(archived).await;
        reachable_sessions() => ok(crate::machines::reachable_sessions().await);
        share_machines() => ok(crate::machines::sharing().await);
        set_share_machines(on: bool) => crate::machines::set_sharing(on).await;
        prompt_suggestions() => ok(crate::session::prompt_suggestions().await);
        set_prompt_suggestions(on: bool) => crate::session::set_prompt_suggestions(on).await;
        get_session_by_id(session_id: String, turns: Option<u32>, lite: Option<bool>, bot: Option<bool>, part: Option<bool>) => store::get_session_by_id(&session_id, turns, lite, bot, part).await;
        get_session_page(session_id: String, before: u64, turns: u32, bot: Option<bool>, lite: Option<bool>) => store::get_session_page(&session_id, before, turns, bot, lite).await;
        get_session_calls(session_id: String, call_ids: Vec<String>) => store::get_session_calls(&session_id, call_ids).await;
        list_subagents(session_id: String, also: Vec<String>, cursor: Option<store::SubagentCursor>, limit: u32, live: Option<Vec<String>>) => store::list_subagents(session_id, also, cursor, limit, live).await;
        list_attachments(session_id: String, before: u64, limit: u32) => store::list_attachments(&session_id, before, limit).await;
        get_session_since(session_id: String, after: Vec<String>) => store::get_session_since(&session_id, after).await;

        // Agents and models.
        agent_availability() => ok(crate::agent_availability(sink).await);
        list_models(harness: Option<Harness>) => ok(crate::list_models(sink, harness).await);
        refresh_models() => ok(crate::refresh_models().await);
        set_fx_provider(provider: String) => crate::set_fx_provider(provider).await;
        list_slash_commands(cwd: String, harness: Harness) => crate::list_slash_commands(&cwd, harness).await;
        agent_accounts(cwd: String) => ok(crate::accounts::agent_accounts(cwd).await);
        agent_auth_options(harness: Harness, provider: Option<String>) =>
            ok(crate::accounts::agent_auth_options(harness, provider).await);
        agent_sign_in_choices(harness: Harness) => ok(crate::accounts::agent_sign_in_choices(harness).await);
        add_agent_account(harness: Harness, provider: Option<String>, auth: String, key: Option<String>) =>
            crate::accounts::add_agent_account(harness, provider, auth, key).await;
        sign_out_agent(harness: Harness, provider: Option<String>) =>
            crate::accounts::sign_out_agent(harness, provider).await;
        check_agent_updates() => ok(crate::agent_updates::check_agent_updates().await);
        update_agents() => ok(crate::agent_upkeep::update_agents(sink).await);
        set_auto_update_agents(on: bool) => crate::agent_upkeep::set_auto_update_agents(on).await;
        set_dray_beta(on: bool) => crate::agent_upkeep::set_dray_beta(on).await;
        update_agent(harness: Harness) => crate::agent_updates::update_agent(harness).await;
        install_agent(harness: Harness) => crate::agent_updates::install_agent(harness).await;
        recheck_agent(harness: Harness) => ok(crate::agent_updates::recheck_agent(harness).await);
        acp_registry() => crate::acp_registry().await;
        acp_agent_add(id: String) => crate::acp_agent_add(sink, id).await;
        acp_agent_add_custom(command: String) => crate::acp_agent_add_custom(sink, command).await;
        acp_agent_remove(id: String) => crate::acp_agent_remove(sink, id).await;
        acp_agents() => ok(crate::acp_agents().await);
        acp_agent_sign_in(id: String, method: Option<String>, row: Option<String>, home: Option<bool>, n: Option<u32>) =>
            crate::acp_agent_sign_in(sink, id, method, row, home.unwrap_or(false), n).await;
        acp_agent_adopt(agent: crate::harness::acp_agent::AcpAgent) => crate::acp_agent_adopt(sink, agent).await;

        // Projects and settings.
        list_projects() => crate::projects::list_projects().await;
        new_scratch_dir(hint: String) => crate::scratch::new_dir(&hint).await.map_err(crate::Fail::from);
        add_project(path: String) => tell_projects(&sink, crate::projects::add_project(&path).await);
        github_repos() => crate::projects::github_repos().await;
        github_repo_access(slug: String) => ok(crate::projects::github_repo_access(slug).await);
        work_suggestions(cwd: String) => ok(crate::git::work_suggestions(cwd).await);
        clone_github_repo(slug: String) => tell_projects(&sink.clone(), crate::projects::clone_github_repo(slug, sink).await);
        remove_project(path: String) => tell_projects(&sink, crate::projects::remove_project(&path).await);
        set_last_selected_project(path: String) => crate::projects::set_last_selected_project(&path).await;
        set_project_space(path: String, space: Option<String>) => tell_projects(&sink, crate::projects::set_project_space(&path, space).await);
        set_project_runs_on(path: String, runs_on: Option<String>) => tell_projects(&sink, crate::projects::set_project_runs_on(&path, runs_on).await);
        move_project(path: String, delta: isize) => tell_projects(&sink, crate::projects::move_project(&path, delta).await);
        retag_space(from: String, to: Option<String>) => tell_projects(&sink, crate::projects::retag_space(&from, to, sink.clone()).await);
        analytics_identity() => ok(crate::analytics::analytics_identity().await);
        analytics_setting() => ok(crate::analytics::analytics_setting().await);
        // A keyless server's errors, for the app to report as its own (#2240).
        analytics_take_held() => ok(crate::analytics::take_held());
        analytics_take_usage() => ok(crate::analytics::take_usage());
        set_analytics_enabled(on: bool) => crate::analytics::set_analytics_enabled(on).await;
        track_feature(feature: String, target: Option<crate::BrowserTarget>) => ok(crate::track_feature(feature, target));
        track_render_error(code: Option<u32>, frames: Vec<String>) => ok(crate::script_errors::track_render_error(code, frames));
        track_script_error(kind: crate::script_errors::ScriptErrorKind, thrown: crate::script_errors::Thrown, frames: Vec<String>, command: Option<String>) =>
            ok(crate::script_errors::track_script_error(kind, thrown, frames, command));
        track_call_failed(command: String, class: crate::script_errors::CallFailure, remote: bool, method: Option<crate::script_errors::CloudMethod>, path: Option<String>) =>
            ok(crate::script_errors::track_call_failed(command, class, remote, method, path));
        track_active_day() => ok(crate::analytics::track_active_day());
        track_sign_in_gate(step: crate::analytics::GateStep, reason: crate::analytics::GateReason) => ok(crate::analytics::track_sign_in_gate(step, reason));
        track_onboarding(step: crate::analytics::OnboardingStep, outcome: crate::analytics::OnboardingOutcome, detail: Option<crate::analytics::OnboardingDetail>) =>
            ok(crate::analytics::track_onboarding(step, outcome, detail));
        // The panel opening, which nothing else reaches the server for; counted
        // by `island_used` off the connection, so the call itself does nothing.
        island_opened() => ok(());

        // Git and files.
        list_branches(cwd: String) => git::list_branches(&cwd).await;
        checkout_branch(cwd: String, branch: String, stash: bool) => git::checkout_branch(&cwd, &branch, stash).await;
        changes_since(cwd: String, baseline: String, head: Option<String>) =>
            git::changes_since(&cwd, &baseline, head.as_deref()).await;
        file_change(cwd: String, base: String, head: String, path: String, old_path: Option<String>) =>
            git::file_change(&cwd, &base, &head, &path, old_path.as_deref()).await;
        head_tree(cwd: String) => ok(crate::head_tree(cwd).await);
        work_status(cwd: String) => ok(crate::work_status(cwd).await);
        log_commits(cwd: String, limit: u32, skip: u32) => git::log_commits(&cwd, limit, skip).await;
        log_branch_commits(cwd: String, limit: u32, skip: u32) => git::log_branch_commits(&cwd, limit, skip).await;
        warm_file_index(cwd: String) => files::warm_file_index(cwd).await;
        search_files(cwd: String, query: String, limit: usize) => files::search_files(cwd, query, limit).await;
        list_dir(cwd: String, dir: String) => files::list_dir(cwd, dir).await;
        read_file(path: String) => read_file(&path).await;
        // Servers listening on *this* machine, which is the one a forwarded
        // port reaches.
        list_local_servers(session_id: String) => crate::local_servers::list_local_servers(session_id).await;
        share_port(session_id: String, port: u16) => crate::share::share_port(session_id, port).await;
        stop_share(session_id: String, port: u16) => ok(crate::share::stop_share(session_id, port));
        share_ready(session_id: Option<String>, port: Option<u16>) => ok(crate::share::share_ready(session_id, port).await);
        read_attachments(paths: Vec<String>) => ok(crate::attachments::read_attachments(paths).await);
        list_drafts() => crate::drafts::list_drafts().await;
        save_draft(draft: Value) => crate::drafts::save_draft(draft).await;
        // The island's ⌘S. Unlike `save_draft`, which the app's own autosave
        // calls on every pause in typing, it says so: nothing else tells the app.
        create_draft(draft: Value) => {
            let saved = crate::drafts::save_draft(draft).await;
            if saved.is_ok() {
                sink.emit(crate::drafts::DRAFTS_CHANGED, ()).ok();
            }
            saved
        };
        delete_draft(id: String) => crate::drafts::delete_draft(id).await;
        list_bots() => crate::bots::list_bots().await;
        greet_next(id: String, messages: Vec<String>) => ok(crate::bots::greet_next(id, messages, sink).await);
        create_bot(name: String, avatar: Option<crate::bots::BotAvatar>, space: Option<String>) =>
            tell_bots(&sink, crate::bots::create_bot(name, avatar, space).await);
        bot_previews(session_ids: Vec<String>) => crate::bots::bot_previews(session_ids).await;
        bot_task_reply(session_id: String, task_id: String) => crate::bots::bot_task_reply(session_id, task_id).await;
        nudge_bot(session_id: String, problem: Option<String>, ready: Option<u32>, judged: Option<String>) => crate::orchestration::nudge_bot(session_id, problem, ready, judged, sink).await;
        auto_merge_card(session_id: String, task_id: String, number: u64, url: String, branch: String) =>
            crate::orchestration::auto_merge_card(session_id, task_id, number, url, branch, sink).await;
        start_bot(id: String, harness: crate::session::Harness, model: crate::models::ModelId, effort: Option<crate::models::Effort>, permission_mode: crate::events::ApprovalPolicy, fast: bool) =>
            crate::bots::start_bot(id, harness, model, effort, permission_mode, fast, sink).await;
        delete_bot(id: String) => tell_bots(&sink.clone(), crate::bots::delete_bot(id, sink).await);
        // Edit bot's Runs on: the old server's steps and the new one's, in turn.
        begin_bot_move(id: String, move_id: String) => crate::bots::transfer::begin_bot_move(id, move_id).await;
        keep_bot_move(move_id: String) => crate::bots::transfer::keep_bot_move(move_id).await;
        receive_bot_move(move_id: String, path: String) => crate::bots::transfer::receive_bot_move(move_id, path).await;
        leave_bot_move(move_id: String) => crate::bots::transfer::leave_bot_move(move_id, sink).await;
        finish_bot_move(move_id: String) => crate::bots::transfer::finish_bot_move(move_id, sink).await;
        drop_bot_move(move_id: String) => crate::bots::transfer::drop_bot_move(move_id, sink).await;
        export_bot() => crate::bots::transfer::refuse_old_move(None).await;
        import_bot(path: String) => crate::bots::transfer::refuse_old_move(Some(path)).await;
        edit_bot(id: String, name: String, avatar: crate::bots::BotAvatar, permission_mode: Option<crate::events::ApprovalPolicy>) => crate::bots::edit_bot(id, name, avatar, permission_mode, sink).await;
        set_bot_order(places: std::collections::HashMap<String, i64>) => crate::bots::set_bot_order(places, sink).await;
        set_bot_space(id: String, space: Option<String>) => crate::bots::set_bot_space(id, space, sink).await;
        set_bot_auto_merge(id: String, on: bool) => crate::bots::auto_merge::set_bot_auto_merge(id, on, sink).await;
        bot_learned_diff(session_id: String, commit: String, path: String) => crate::bots::bot_learned_diff(session_id, commit, path).await;
        bot_undo_learned(session_id: String, commit: String, path: String) => crate::bots::bot_undo_learned(session_id, commit, path, sink).await;
        list_routines(bot_id: String) => crate::routines::list_routines(bot_id).await;
        set_routine_paused(id: String, paused: bool) => crate::routines::set_routine_paused(id, paused, sink).await;
        delete_routine(id: String) => crate::routines::delete_routine(id, sink).await;
        update_routine(id: String, name: String, prompt: String) => crate::routines::update_routine(id, name, prompt, sink).await;
        list_library(bot_id: String) => crate::library::list_library(bot_id).await;
        remove_library_item(bot_id: String, id: String) => crate::library::remove_library_item(bot_id, id, sink).await;
        set_library_pinned(bot_id: String, key: String, pinned: bool) => crate::library::set_library_pinned(bot_id, key, pinned, sink).await;

        // One of MCP's tools, from a machine that reaches this one, for an assistant connected there.
        mcp_tool(name: String, args: Value) => crate::mcp::for_machine(name, args, sink).await;
        // The assistants on the account this server is signed in to.
        mcp_assistants() => crate::mcp::account::assistants().await;
        mcp_set_servers(id: String, servers: Value) => crate::mcp::account::set_servers(&id, servers).await;
        mcp_sign_out(id: String) => crate::mcp::account::sign_out(&id).await;
        // This server's link to an org at drayhq.com.
        org_link_state() => ok(crate::org_link::state(&sink).await);
        org_link_start() => crate::org_link::start(sink).await;
        org_link_cancel() => ok(crate::org_link::cancel(sink).await);
        org_unlink() => crate::org_link::unlink(sink).await;
        // Who the app on this machine is signed in to drayhq.com as.
        account_state(gate: Option<bool>) => ok(crate::dray_account::state(&sink, gate.unwrap_or(false)).await);
        account_sign_in_start(method: crate::dray_account::SignInMethod) => crate::dray_account::start(sink, method).await;
        account_sign_in_cancel() => ok(crate::dray_account::cancel(sink).await);
        account_reachable() => ok(crate::dray_account::reachable().await);
        account_sign_out() => crate::dray_account::sign_out(sink).await;
        // Settings › Cloud: the site's Dray Cloud API, and a project's setup read off its files.
        cloud_api(method: String, path: String, body: Option<serde_json::Value>) => crate::dray_account::cloud_api(method, path, body).await;
        detect_cloud_setup(path: String) => crate::cloud_setup::detect_cloud_setup(path).await;
        detect_cloud_setup_github(repo: String) => crate::cloud_setup::detect_cloud_setup_github(repo).await;
        // An agent's own sign-in, run on this server: its credential stays in
        // the agent's store here and never reaches Dray.
        agent_login_start(agent: String) => crate::agent_login::start(agent).await;
        agent_login_finish(code: String) => crate::agent_login::finish(code).await;
        agent_login_wait() => crate::agent_login::wait().await;
        agent_login_again(agent: String) => crate::agent_login::again(agent).await;
        agent_login_cancel() => ok(crate::agent_login::cancel().await);
        // Bring your own Boat (#1861): the reader's key, their project bases, their task machines.
        boat_account(provider: Option<String>) => ok(crate::byo_boat::boat_account(provider).await);
        sandbox_accounts() => ok(crate::byo_boat::sandbox_accounts().await);
        sandbox_plugins() => ok(crate::byo_boat::sandbox_plugins().await);
        plugin_listings(fresh: bool) => crate::byo_boat::plugin_listings(fresh).await;
        plugin_add(source: String) => crate::byo_boat::plugin_add(source).await;
        plugin_remove(id: String) => crate::byo_boat::plugin_remove(id).await;
        boat_connect(key: String, provider: Option<String>) => telling(sink, crate::byo_boat::boat_connect(key, provider)).await;
        sandbox_add(key: String, provider: String) => telling(sink, crate::byo_boat::sandbox_add(key, provider)).await;
        boat_disconnect(provider: Option<String>) => telling(sink, crate::byo_boat::boat_disconnect(provider)).await;
        boat_sign_ins(provider: Option<String>) => crate::byo_boat::boat_sign_ins(provider).await;
        boat_sign_in(agent: String, provider: Option<String>) => crate::byo_boat::boat_sign_in(agent, provider).await;
        boat_sign_in_code(code: String, provider: Option<String>) => crate::byo_boat::boat_sign_in_code(code, provider).await;
        boat_sign_in_state(agent: String, provider: Option<String>) => crate::byo_boat::boat_sign_in_state(agent, provider).await;
        boat_sign_in_cancel(provider: Option<String>) => crate::byo_boat::boat_sign_in_cancel(provider).await;
        boat_home_connect(provider: Option<String>) => crate::byo_boat::boat_home_connect(provider).await;
        boat_home_disconnect(provider: Option<String>) => crate::byo_boat::boat_home_disconnect(provider).await;
        boat_home_acp_begin(agent: String, provider: Option<String>) => crate::byo_boat::boat_home_acp_begin(agent, provider).await;
        boat_home_acp_finish(agent: String, provider: Option<String>) => crate::byo_boat::boat_home_acp_finish(agent, provider).await;
        boat_sign_in_start(agent: String, provider: Option<String>) => crate::byo_boat::boat_sign_in_start(agent, provider).await;
        boat_sign_in_key(agent: String, auth: String, key_provider: Option<String>, key: String, provider: Option<String>) =>
            crate::byo_boat::boat_sign_in_key(agent, auth, key_provider, key, provider).await;
        boat_sign_in_progress(provider: Option<String>) => crate::byo_boat::boat_sign_in_progress(provider).await;
        boat_github_repos(provider: Option<String>) => crate::byo_boat::boat_github_repos(provider).await;
        boat_bases(provider: Option<String>) => crate::byo_boat::boat_bases(provider).await;
        boat_base_save_setup(repo: String, setup: crate::byo_boat::SetupSave, provider: Option<String>) => crate::byo_boat::boat_base_save_setup(repo, setup, provider).await;
        boat_base_reveal(repo: String, provider: Option<String>) => crate::byo_boat::boat_base_reveal(repo, provider).await;
        boat_base_build(repo: String, current: bool, provider: Option<String>) => crate::byo_boat::boat_base_build(repo, current, provider).await;
        boat_base_cancel(repo: String, provider: Option<String>) => crate::byo_boat::boat_base_cancel(repo, provider).await;
        boat_base_log(repo: String, step: Option<String>, provider: Option<String>) => crate::byo_boat::boat_base_log(repo, step, provider).await;
        boat_base_delete(repo: String, provider: Option<String>) => crate::byo_boat::boat_base_delete(repo, provider).await;
        boat_base_update_dray(repo: String, channel: String, at_least: Option<String>, provider: Option<String>) => crate::byo_boat::boat_base_update_dray(repo, channel, at_least, provider).await;
        boat_base_update_agents(repo: String, provider: Option<String>) => crate::byo_boat::boat_base_update_agents(repo, provider).await;
        boat_home_update_agents(provider: Option<String>) => crate::byo_boat::boat_home_update_agents(provider).await;
        boat_base_set_auto(repo: String, auto: Option<crate::byo_boat::AutoRebuild>, provider: Option<String>) => crate::byo_boat::boat_base_set_auto(repo, auto, provider).await;
        boat_home(provider: Option<String>) => crate::byo_boat::boat_home(provider).await;
        boat_home_update_dray(channel: String, at_least: Option<String>, provider: Option<String>) => crate::byo_boat::boat_home_update_dray(channel, at_least, provider).await;
        boat_start_machine(repo: String, size: Option<String>, provider: Option<String>) => Box::pin(crate::byo_boat::boat_start_machine(repo, size, provider)).await;
        boat_sizes(provider: Option<String>) => crate::byo_boat::boat_sizes(provider).await;
        boat_set_size(size: String, provider: Option<String>) => crate::byo_boat::boat_set_size(size, provider).await;
        boat_wake(id: String) => crate::byo_boat::boat_wake(id).await;
        boat_drop(id: String) => crate::byo_boat::boat_drop(id).await;
        read_doc(path: String) => crate::docs::read_doc(path).await;
        save_doc(path: String, text: String, expect: Option<String>) => crate::docs::save_doc(path, text, expect).await;

        // GitHub and issues.
        prs_for_branch(cwd: String, branch: String) => github::prs_for_branch(cwd, branch).await;
        pr_marks(cwd: String, listing: Option<bool>) => github::pr_marks(cwd, listing).await;
        pr_detail(cwd: String, number: u64) => github::pr_detail(cwd, number).await;
        pr_search(owner: Option<String>, org: Option<bool>, filter: Option<github::PrSearchFilter>) =>
            github::pr_search(owner, org, filter).await;
        repo_checkouts(paths: Vec<String>, repos: Vec<String>) => crate::git::repo_checkouts(paths, repos).await;
        merge_pr(cwd: String, number: u64, method: MergeMethod, settle: Option<String>) =>
            github::merge_pr(cwd, number, method, settle, sink).await;
        delete_branch(cwd: String, number: u64) => github::delete_branch(cwd, number).await;
        reopen_pr(cwd: String, number: u64) => github::reopen_pr(cwd, number).await;
        mark_pr_ready(cwd: String, number: u64) => github::mark_pr_ready(cwd, number).await;
        recheck_gh() => ok(github::recheck_gh().await);
        recheck_glab() => ok(github::recheck_glab().await);
        install_gh() => github::install_gh().await;
        ensure_git() => crate::tool_install::ensure_git().await;
        merge_access(cwd: String) => ok(github::merge_access(cwd).await);
        get_integrations() => ok(issues::get_integrations().await);
        github_repo(cwd: String) => ok(issues::github_repo(cwd).await);
        connect_linear(key: String) => telling(sink, issues::connect_linear(key)).await;
        disconnect_linear() => telling(sink, issues::disconnect_linear()).await;
        connect_tracker(id: String, fields: issues::plugin::Auth) => telling(sink, issues::connect_tracker(id, fields)).await;
        disconnect_tracker(id: String) => telling(sink, issues::disconnect_tracker(id)).await;
        list_issues(query: IssueQuery, limit: usize) => issues::list_issues(query, limit).await;
        list_issues_page(query: IssueQuery, after: Option<String>, limit: usize) => issues::list_issues_page(query, after, limit).await;
        create_issue(tracker: IssueTracker, issue: issues::NewIssue) => issues::create_issue(tracker, issue).await;
        comment_issue(identifier: String, id: Option<String>, body: String) => issues::comment_issue(identifier, id, body).await;
        set_issue_tracker(tracker: IssueTracker, on: bool) => telling(sink, issues::set_issue_tracker(tracker, on)).await;
        get_issue(identifier: String, id: Option<String>) => issues::get_issue(identifier, id).await;
        update_issue(identifier: String, id: String, state_id: Option<String>, priority: Option<IssuePriority>) =>
            issues::update_issue(identifier, id, state_id, priority).await;
        fetch_issue_asset(url: String) => issues::fetch_issue_asset(url).await;
        list_issue_filters(tracker: IssueTracker, repo: Option<String>) => issues::list_issue_filters(tracker, repo).await;
        unlink_issue(session_id: String, key: String) => issues::unlink_issue(session_id, key, sink).await;
    }
}

#[cfg(test)]
mod tests {
    /// Another client connecting mid-install sees a moved binary and asks for a
    /// restart, which waits for `idle::updating` to clear.
    #[cfg(all(unix, not(feature = "desktop")))]
    #[tokio::test]
    async fn an_update_asked_for_holds_the_restart_off_until_it_ends() {
        let dir = std::env::temp_dir().join(format!("dray-install-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::test_script::script(&dir.join("dray"), "#!/bin/sh\ncd \"$(dirname \"$0\")\"; touch started; sleep 1; echo new > dray-serve\n");
        std::fs::write(dir.join("dray-serve"), "old").unwrap();
        super::STARTED_FROM.set((dir.join("dray-serve"), super::stamp_of(&dir.join("dray-serve")))).unwrap();

        let install = tokio::spawn(super::install_update("stable"));
        while !dir.join("started").exists() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(crate::idle::updating());
        assert_eq!(install.await.unwrap(), Ok(true));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn host(connection: u64) -> super::Host {
        let (frames, _) = tokio::sync::mpsc::unbounded_channel();
        super::Host { connection, browser: false, frames, waiting: Default::default() }
    }

    /// #1629: an older host connection closing last must hand host back to the
    /// app still connected, never leave no host behind it.
    #[test]
    fn a_host_leaving_hands_on_to_the_one_still_open() {
        use super::{Hosts, Left};
        let mut hosts = Hosts::default();
        hosts.offer(host(1));
        hosts.offer(host(2));
        assert_eq!(hosts.current().map(|h| h.connection), Some(2), "the newest answers");
        assert_eq!(hosts.leave(2), Left::HandedOn);
        assert_eq!(hosts.current().map(|h| h.connection), Some(1));

        hosts.offer(host(3));
        assert_eq!(hosts.leave(1), Left::Unseen, "an older one leaving changes nothing seen");
        assert_eq!(hosts.current().map(|h| h.connection), Some(3));
        assert_eq!(hosts.leave(9), Left::Unseen, "a connection that never hosted");
        assert_eq!(hosts.leave(3), Left::NoHost);
        assert!(hosts.current().is_none());
    }

    #[test]
    fn a_range_is_read_as_http_writes_it() {
        use super::{byte_span, ByteSpan::*};
        assert_eq!(byte_span(None, 100), Whole);
        assert_eq!(byte_span(Some("bytes=0-1"), 100), Part(0, 1));
        assert_eq!(byte_span(Some("bytes=10-"), 100), Part(10, 99));
        assert_eq!(byte_span(Some("bytes=90-500"), 100), Part(90, 99), "the end is clamped");
        assert_eq!(byte_span(Some("bytes=-10"), 100), Part(90, 99));
        assert_eq!(byte_span(Some("bytes=-500"), 100), Part(0, 99));
        assert_eq!(byte_span(Some("bytes=100-"), 100), Unsatisfiable);
        assert_eq!(byte_span(Some("bytes=5-2"), 100), Unsatisfiable);
        assert_eq!(byte_span(Some("bytes=0-1,5-6"), 100), Whole, "many ranges answer whole");
        assert_eq!(byte_span(Some("items=0-1"), 100), Whole);
        assert_eq!(byte_span(Some("bytes=0-"), 0), Unsatisfiable);
    }

    #[test]
    fn only_a_file_or_upload_naming_via_is_relayed() {
        use super::relayed;
        assert!(relayed("GET /file?path=%2Fa&via=69b4 HTTP/1.1"));
        assert!(relayed("POST /upload?via=69b4&name=a.wav HTTP/1.1"));
        assert!(!relayed("GET /file?path=%2Fvia%3Dx HTTP/1.1"), "a path holding via= is not a via");
        assert!(!relayed("GET /file?path=%2Fa HTTP/1.1"));
        assert!(!relayed("GET /?via=69b4 HTTP/1.1"), "the socket's upgrade carries via in its hello");
    }

    /// The phone hashes the token it holds the same way (`serverId` in its
    /// Store.swift, whose test pins this value too), or the copies never match.
    #[test]
    fn server_id_is_the_phones_hash_of_the_token() {
        assert_eq!(super::server_id("test-token"), "4b3f3d0f73afd9cc");
    }

    use super::*;

    /// Shapes measured off a real AppImage's environment: AppRun prepends its
    /// mount and appends what was there, a hook replaces a value outright, and
    /// a variable that was unset comes back as the mount alone.
    #[cfg(all(target_os = "linux", feature = "desktop"))]
    #[test]
    fn appimage_entries_are_taken_back_out() {
        use std::ffi::OsString;
        let m = "/tmp/.mount_Dray.Ab";
        let vars = [
            ("PATH", format!("{m}/usr/bin/:{m}/usr/sbin/:/usr/local/bin:/usr/bin")),
            ("LD_LIBRARY_PATH", format!("{m}/usr/lib/:{m}/usr/lib/x86_64-linux-gnu/:")),
            ("GTK_PATH", format!("{m}//usr/lib/gtk-3.0")),
            ("APPIMAGE", "/home/me/Dray.AppImage".into()),
            ("HOME", "/home/me".into()),
        ]
        .into_iter()
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let undo = undo_mount_entries(vars, b"/tmp/.mount_");
        let get = |k: &str| undo.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        assert_eq!(get("PATH"), Some(Some("/usr/local/bin:/usr/bin".into())));
        assert_eq!(get("LD_LIBRARY_PATH"), Some(None));
        assert_eq!(get("GTK_PATH"), Some(None));
        // The server's own stamp reads it, and it names no mount.
        assert_eq!(get("APPIMAGE"), None);
        assert_eq!(get("HOME"), None);
    }

    /// The local peer reads nothing and the socket takes nothing, so both
    /// directions sit in a write.
    #[tokio::test]
    async fn a_pipe_stuck_writing_both_ways_ends() {
        use tokio::io::AsyncWriteExt;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut peer = TcpStream::connect(addr).await.unwrap();
        let (tcp, _) = listener.accept().await.unwrap();
        tokio::spawn(async move { while peer.write_all(&[0; 1024]).await.is_ok() {} });

        let stuck = Box::pin(futures_util::sink::unfold((), |_, _: Message| {
            std::future::pending::<Result<(), std::io::Error>>()
        }));
        let flood = futures_util::stream::repeat_with(|| Ok::<_, std::io::Error>(Message::binary(vec![0; 1 << 20])));
        tokio::time::timeout(PIPE_SILENCE * 3, pipe(stuck, flood, tcp)).await.expect("the pipe never ended");
    }

    #[test]
    fn a_second_start_keeps_the_token() {
        let dir = std::env::temp_dir().join(format!("dray-serve-token-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("serve-token");

        let first = token_at(&path).unwrap();
        assert_eq!(first.len(), 64);
        assert_eq!(token_at(&path).unwrap(), first);

        for broken in ["", "not a token", &first[..32]] {
            std::fs::write(&path, broken).unwrap();
            let minted = token_at(&path).unwrap();
            assert_ne!(minted, broken, "{broken:?} is not reused");
            assert_eq!(minted.len(), 64);
        }

        std::fs::remove_file(&path).unwrap();
        assert_ne!(token_at(&path).unwrap(), first, "deleting the file rotates");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn local_origins() {
        for origin in [
            "http://localhost:1420",
            "http://127.0.0.1:5173",
            "https://localhost",
            "http://[::1]:8080",
        ] {
            assert!(local_origin(origin), "{origin}");
        }
        for origin in [
            "https://evil.test",
            "http://localhost.evil.test",
            "http://127.0.0.1.evil.test:80",
            "http://evil.test/localhost",
            "file://localhost",
            "null",
        ] {
            assert!(!local_origin(origin), "{origin}");
        }
    }

    #[test]
    fn the_tunnels_own_origin_and_no_other() {
        let file = std::env::temp_dir().join(format!("dray-tunnel-url-{}", uuid::Uuid::new_v4().simple()));
        assert!(!tunnel_origin("https://a-b-c.trycloudflare.com", &file), "no tunnel, no origin");
        std::fs::write(&file, "https://a-b-c.trycloudflare.com\n").unwrap();
        assert!(tunnel_origin("https://a-b-c.trycloudflare.com", &file));
        for other in ["https://x-y-z.trycloudflare.com", "http://a-b-c.trycloudflare.com", "https://a-b-c.trycloudflare.com.evil.test", ""] {
            assert!(!tunnel_origin(other, &file), "{other}");
        }
        std::fs::write(&file, "").unwrap();
        assert!(!tunnel_origin("", &file), "an empty file names nothing");
        std::fs::remove_file(&file).ok();
    }

    /// Whoever hosts, hosts for the whole process, so one of these runs at a time.
    static HOSTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[tokio::test]
    async fn only_the_island_is_handed_the_apps_links() {
        let _one = HOSTING.lock().await;
        assert!(island_links(false).await.is_err());
        assert_eq!(island_links(true).await, Ok(json!([])), "no app connected is no links");
    }

    /// An island killed as it dictates tells the app nothing, so the server says
    /// it: the microphone is the app's. One that never dictated closes none.
    #[tokio::test]
    async fn an_island_going_away_closes_the_microphone() {
        type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;
        let _one = HOSTING.lock().await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                tokio::spawn(async move {
                    connection(tcp, Sink::new(|_, _| {}), Hub::default(), "tok", Path::new("/nonexistent"), true).await.ok();
                });
            }
        });
        let says = async |who: Value| {
            let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
            let mut hello = json!({ "v": PROTOCOL, "token": "tok" });
            hello.as_object_mut().unwrap().extend(who.as_object().unwrap().clone());
            ws.send(Message::text(hello.to_string())).await.unwrap();
            ws
        };
        let mut app = says(json!({ "host": { "browser": false }, "client": "desktop" })).await;
        while host_list().current().is_none() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        /// The app's next call out of `cmds`, within `wait` milliseconds.
        async fn asked(app: &mut Socket, cmds: &[&str], wait: u64) -> Option<Value> {
            let read = async {
                while let Some(Ok(message)) = app.next().await {
                    let frame: Value = serde_json::from_str(&frame_in(message).unwrap_or_default()).unwrap_or_default();
                    if frame["cmd"].as_str().is_some_and(|cmd| cmds.contains(&cmd)) {
                        return Some(frame);
                    }
                }
                None
            };
            tokio::time::timeout(std::time::Duration::from_millis(wait), read).await.ok().flatten()
        }
        const CLOSE: &str = "cancel_transcription";
        let calls = async |client: &str, cmd: &str| {
            let mut ws = says(json!({ "client": client })).await;
            ws.send(Message::text(json!({ "id": 1, "cmd": cmd, "args": {} }).to_string())).await.unwrap();
            ws
        };
        // Read to the end, or the socket is reset and the call may go unread.
        async fn goes(mut ws: Socket) {
            ws.close(None).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
        }

        for (client, cmd) in [("island", "island_opened"), ("ios", "transcription_level")] {
            goes(calls(client, cmd).await).await;
            assert_eq!(asked(&mut app, &[CLOSE], 200).await, None, "{client} {cmd}");
        }
        // A recording may have begun before this server did, so the level counts.
        let idle = calls("island", "transcription_level").await;
        while DICTATING.lock().unwrap().is_none() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        let first = *DICTATING.lock().unwrap();
        let dictating = calls("island", "transcription_level").await;
        while *DICTATING.lock().unwrap() == first {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        goes(idle).await;
        assert_eq!(asked(&mut app, &[CLOSE], 200).await, None, "another island dictates now");
        goes(dictating).await;
        assert!(asked(&mut app, &[CLOSE], 5000).await.is_some());
        goes(calls("island", "start_transcription").await).await;
        // Only a server with the app beside it hands the start on.
        #[cfg(feature = "desktop")]
        {
            let both = ["start_transcription", CLOSE];
            let two = [asked(&mut app, &both, 5000).await.unwrap(), asked(&mut app, &both, 5000).await.unwrap()];
            assert!(two.iter().any(|call| call["cmd"] == CLOSE));
            let start = two.iter().find(|call| call["cmd"] != CLOSE).unwrap();
            app.send(Message::text(json!({ "reply": start["call"], "ok": null }).to_string())).await.unwrap();
        }
        assert!(asked(&mut app, &[CLOSE], 5000).await.is_some(), "once more for a start the first overtook");
        drop(app);
        while host_list().current().is_some() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    /// The listener Remote access puts on the internet takes nobody for the app
    /// or the island: a client that says it is either is a plain one, given no
    /// machine's token and asked nothing. The local one takes both.
    #[tokio::test]
    async fn a_client_from_outside_is_never_the_app_or_the_island() {
        type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;
        async fn says(port: u16, who: Value) -> Socket {
            let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}")).await.unwrap();
            let mut hello = json!({ "v": PROTOCOL, "token": "tok" });
            hello.as_object_mut().unwrap().extend(who.as_object().unwrap().clone());
            ws.send(Message::text(hello.to_string())).await.unwrap();
            ws
        }
        /// The next frame with `key`, past the events of other tests' sessions.
        async fn next(ws: &mut Socket, key: &str) -> Value {
            let read = async {
                loop {
                    let text = frame_in(ws.next().await.unwrap().unwrap()).unwrap_or_default();
                    let frame: Value = serde_json::from_str(&text).unwrap_or_default();
                    if frame.get(key).is_some() {
                        return frame;
                    }
                }
            };
            tokio::time::timeout(std::time::Duration::from_secs(5), read).await.expect("an answer")
        }
        async fn asks_for_links(ws: &mut Socket) -> Value {
            ws.send(Message::text(json!({ "id": 1, "cmd": "island_links" }).to_string())).await.unwrap();
            next(ws, "id").await
        }

        let _one = HOSTING.lock().await;
        let sink = Sink::new(|_, _| {});
        let nowhere = PathBuf::from("/nonexistent");
        let (outside, served) =
            crate::remote_access::own_listener(sink.clone(), "tok".into(), nowhere.clone()).await.unwrap();
        tokio::spawn(served);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local = listener.local_addr().unwrap().port();
        tokio::spawn(listen(listener, HUB.clone(), sink, "tok".into(), nowhere.into(), true));

        let mut posing = says(outside, json!({ "host": { "browser": true }, "client": "desktop" })).await;
        next(&mut posing, "v").await;
        assert_eq!(asks_for_links(&mut posing).await["err"], "unknown command island_links");
        assert!(host_list().current().is_none(), "it hosts nothing");

        HOSTS_ON.set(local).unwrap();
        let mut forwarded = says(outside, json!({ "forward": local })).await;
        assert_eq!(next(&mut forwarded, "err").await["err"], format!("port {local} is Dray's own"));

        let mut app = says(local, json!({ "host": { "browser": false }, "client": "desktop" })).await;
        assert_eq!(next(&mut app, "call").await["cmd"], "reload_servers");
        let mut posing = says(outside, json!({ "client": "island" })).await;
        next(&mut posing, "v").await;
        assert_eq!(asks_for_links(&mut posing).await["err"], "unknown command island_links");

        let mut island = says(local, json!({ "client": "island" })).await;
        let links = json!([{ "id": "box", "name": "box", "url": "ws://box", "token": "secret" }]);
        let answers = async {
            let asked = next(&mut app, "call").await;
            assert_eq!(asked["cmd"], "island_links");
            app.send(Message::text(json!({ "reply": asked["call"], "ok": links }).to_string())).await.unwrap();
        };
        let (told, ()) = tokio::join!(asks_for_links(&mut island), answers);
        assert_eq!(told["ok"], links);

        drop(app);
        while host_list().current().is_some() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    /// A `dray browser` step goes to the app while it hosts the browser, and to
    /// this server's own Chromium once the app is gone or for one without.
    #[tokio::test]
    async fn browser_steps_follow_the_app() {
        use dray_proto::{BrowserAction, BrowserRequest, Request, Response};
        async fn tabs() -> String {
            let step = BrowserRequest { session_id: "nobody's".into(), action: BrowserAction::Tabs };
            match crate::orchestration::ask_app(Request::Browser(step)).await.unwrap() {
                Response::Browser { output, .. } => output,
                other => panic!("{other:?}"),
            }
        }
        let _one = HOSTING.lock().await;
        assert_eq!(tabs().await, "no tabs");
        for browser in [false, true] {
            let (frames, mut asked) = mpsc::unbounded_channel();
            host_list().offer(Host { connection: 1, browser, frames, waiting: Default::default() });
            let answers = async {
                if !browser {
                    return;
                }
                let call: Value = serde_json::from_str(&asked.recv().await.unwrap()).unwrap();
                assert_eq!((&call["cmd"], &call["args"]["cmd"]), (&json!("request"), &json!("browser")));
                let ok = json!(Response::Browser { output: "the app's".into(), data: Value::Null });
                answered(1, json!({ "reply": call["call"], "ok": ok }));
            };
            let (said, ()) = tokio::join!(tabs(), answers);
            assert_eq!(said, if browser { "the app's" } else { "no tabs" });
            host_list().leave(1);
        }
        assert_eq!(tabs().await, "no tabs");
    }

    /// `dray bot new --machine cloud`, in a build without Tauri too.
    #[tokio::test]
    async fn a_cloud_machine_is_asked_of_the_app_or_refused_without_one() {
        let _one = HOSTING.lock().await;
        let start = || crate::orchestration::elsewhere::start_cloud_bot("Ada");
        let refused = start().await.unwrap_err().to_string();
        assert_eq!(refused, "Dray Cloud starts machines through the Dray app — open it and try again");

        let (frames, mut asked) = mpsc::unbounded_channel();
        host_list().offer(Host { frames, ..host(7001) });
        let app = async {
            // Past what other tests' writes ask of whoever hosts.
            loop {
                let frame: Value = serde_json::from_str(&asked.recv().await.unwrap()).unwrap();
                if frame["cmd"] == "start_cloud_machine" {
                    assert_eq!(frame["args"], json!({ "kind": "bot", "task": "Ada" }));
                    return answered(7001, json!({ "reply": frame["call"], "ok": "m1" }));
                }
            }
        };
        let (id, ()) = tokio::join!(start(), app);
        assert_eq!(id.unwrap(), "m1");
        host_list().leave(7001);
    }

    #[cfg(not(feature = "desktop"))]
    #[tokio::test]
    async fn only_the_island_may_use_the_apps_microphone() {
        use std::sync::atomic::Ordering::Relaxed;
        let _one = HOSTING.lock().await;
        assert!(super::may_dictate("start_transcription", false), "a dray-serve has no app's to use");
        super::BESIDE_APP.store(true, Relaxed);
        let island = crate::transcription::HOSTED.map(|cmd| super::may_dictate(cmd, true));
        let others = crate::transcription::HOSTED.map(|cmd| super::may_dictate(cmd, false));
        let else_ = super::may_dictate("send_msg", false);
        super::BESIDE_APP.store(false, Relaxed);
        assert_eq!((island, others, else_), ([true; 6], [false; 6], true));
    }

    /// Clients offer an app's server app releases and a `dray-serve` CLI ones,
    /// going by this alone where the build has no `desktop`.
    #[cfg(not(feature = "desktop"))]
    #[tokio::test]
    async fn the_welcome_tells_an_apps_server_from_a_dray_serve() {
        use std::sync::atomic::Ordering::Relaxed;
        async fn app() -> Value {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}", listener.local_addr().unwrap());
            tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.unwrap();
                connection(tcp, Sink::new(|_, _| {}), Hub::default(), "tok", Path::new("/nonexistent"), false).await.ok();
            });
            let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
            ws.send(Message::text(json!({ "v": PROTOCOL, "token": "tok" }).to_string())).await.unwrap();
            let welcome = ws.next().await.unwrap().unwrap().into_text().unwrap();
            serde_json::from_str::<Value>(&welcome).unwrap()["app"].clone()
        }
        let _one = HOSTING.lock().await;
        let alone = app().await;
        super::BESIDE_APP.store(true, Relaxed);
        let beside = app().await;
        super::BESIDE_APP.store(false, Relaxed);
        assert_eq!((alone, beside), (json!(false), json!(true)));
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn dictation_via_comes_from_the_connection() {
        let forged = json!({ "via": "island", "path": "/x.wav" });
        assert_eq!(tag_dictation("retry_transcription", forged.clone(), false), json!({ "path": "/x.wav" }));
        assert_eq!(tag_dictation("stop_transcription", Value::Null, true), json!({ "via": "island" }));
        assert_eq!(tag_dictation("send_msg", forged.clone(), false), forged);
    }

    #[test]
    fn hello_names_the_side_behind() {
        let token = "abc";
        assert_eq!(judge_hello(r#"{"v":1,"token":"abc"}"#, token), None);
        assert!(judge_hello(r#"{"v":0,"token":"abc"}"#, token)
            .unwrap()
            .contains("update the Dray app"));
        assert!(judge_hello(r#"{"v":2,"token":"abc"}"#, token)
            .unwrap()
            .contains("update dray-serve"));
        // Version is judged before the token, so an old client is told to
        // update rather than that its token is wrong.
        assert!(judge_hello(r#"{"v":0,"token":"nope"}"#, token)
            .unwrap()
            .contains("update the Dray app"));
        assert_eq!(judge_hello(r#"{"v":1,"token":"abd"}"#, token).as_deref(), Some("wrong token"));
        assert_eq!(judge_hello(r#"{"v":1}"#, token).as_deref(), Some("wrong token"));
        assert!(judge_hello("not json", token).is_some());
    }

    fn ask(session: &str, request: &str) -> Value {
        json!({ "sessionId": session, "payload": { "type": "permission_requested", "requestId": request } })
    }

    fn open(live: &Live) -> Vec<String> {
        live.asks.iter().map(|a| a["payload"]["requestId"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn live_state_keeps_only_answerable_asks() {
        let mut live = Live::default();
        live.note("session_status", &json!({ "sessionId": "s", "status": "in_progress" }));
        live.note("agent_event", &ask("s", "r1"));
        live.note("agent_event", &ask("s", "r2"));
        live.note(
            "agent_event",
            &json!({ "sessionId": "s", "payload": { "type": "permission_decided", "requestId": "r1" } }),
        );
        assert_eq!(open(&live), ["r2"]);

        // A background task outlives the turn and its subagent may be asking.
        live.note(
            "agent_event",
            &json!({ "sessionId": "s", "payload": { "type": "background_tasks_changed", "tasks": [{ "id": "t" }] } }),
        );
        live.note("session_status", &json!({ "sessionId": "s", "status": "completed" }));
        assert_eq!(open(&live), ["r2"]);

        // With the last task gone and no turn running, nothing can answer it.
        live.note(
            "agent_event",
            &json!({ "sessionId": "s", "payload": { "type": "background_tasks_changed", "tasks": [] } }),
        );
        assert!(open(&live).is_empty());
        assert!(live.tasks.is_empty());
        assert!(live.snapshot().contains("\"live_state\""));
    }

    #[test]
    fn live_state_holds_the_latest_queue() {
        let mut live = Live::default();
        live.note("queue_changed", &json!({ "sessionId": "s", "queued": [{ "id": "a" }] }));
        live.note("queue_changed", &json!({ "sessionId": "s", "queued": [{ "id": "a" }, { "id": "b" }] }));
        assert_eq!(live.payload()["queued"][0]["queued"].as_array().unwrap().len(), 2);
        live.note("queue_changed", &json!({ "sessionId": "s", "queued": [] }));
        assert!(live.queued.is_empty());
    }

    #[test]
    fn live_state_holds_a_card_whose_only_task_is_set_aside_on_a_down_machine() {
        let mut live = Live::default();
        let known = json!([{ "sessionId": "t", "archived": false, "aside": true }]);
        live.note("bot_stalls_changed", &json!({ "botId": "b", "rows": [], "tasks": 0, "lastKnown": known }));
        assert_eq!(live.payload()["stalls"][0]["lastKnown"], known);
        live.note("bot_stalls_changed", &json!({ "botId": "b", "rows": [], "tasks": 0 }));
        assert!(live.stalls.is_empty());
    }

    #[test]
    fn live_state_holds_serving_until_the_task_set_moves() {
        let mut live = Live::default();
        live.note("session_serving", &json!({ "sessionId": "s", "ports": [1420] }));
        assert_eq!(live.payload()["serving"][0]["ports"][0], 1420);
        live.note("session_serving", &json!({ "sessionId": "s", "ports": [] }));
        assert!(live.serving.is_empty());
        live.note("session_serving", &json!({ "sessionId": "s", "ports": [1420] }));
        let tasks = json!({ "sessionId": "s", "payload": { "type": "background_tasks_changed", "tasks": [{}] } });
        live.note("agent_event", &tasks);
        assert!(live.serving.is_empty(), "a moved set voids the verdict");
    }

    #[test]
    fn live_state_holds_a_suggestion_until_the_next_turn() {
        let mut live = Live::default();
        live.note("prompt_suggestion", &json!({ "sessionId": "s", "text": "run the tests" }));
        live.note("prompt_suggestion", &json!({ "sessionId": "t", "text": "commit this" }));
        assert_eq!(live.payload()["suggestions"].as_array().unwrap().len(), 2);
        live.note("session_status", &json!({ "sessionId": "s", "status": "in_progress" }));
        assert_eq!(live.payload()["suggestions"][0]["sessionId"], "t");
        live.note("prompt_suggestions_changed", &json!(false));
        assert!(live.suggestions.is_empty(), "off drops every one");
    }

    #[tokio::test]
    async fn files_are_served_from_the_two_directories_alone() {
        let home = std::env::temp_dir().join(format!("dray-serve-test-{}", uuid::Uuid::new_v4()));
        let attachments = home.join("attachments/s");
        std::fs::create_dir_all(&attachments).unwrap();
        std::fs::write(attachments.join("a.png"), b"png").unwrap();
        std::fs::write(home.join("index.json"), b"{}").unwrap();
        let serve = |path: PathBuf| {
            let home = home.clone();
            async move { servable_under(&home, path.to_str().unwrap()).await }
        };

        let inside = attachments.join("a.png");
        assert!(serve(inside.clone()).await.is_some());
        assert!(serve(attachments.join("../../index.json")).await.is_none());
        assert!(serve(home.join("index.json")).await.is_none());
        assert!(serve(PathBuf::from("/etc/passwd")).await.is_none());
        assert_eq!(content_type(&inside), "image/png");
        std::fs::remove_dir_all(&home).ok();
    }

    /// A player's ranges share one connection until it asks for the close.
    #[tokio::test]
    async fn ranges_share_one_connection() {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

        let dir = store::get_home_app_dir().await.unwrap().join(format!("attachments/{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("clip.mp4");
        std::fs::write(&path, (0..100u8).collect::<Vec<_>>()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            while let Ok(Some(kept)) = file(stream, "tok").await {
                stream = kept;
            }
        });

        let mut conn = BufReader::new(tokio::net::TcpStream::connect(addr).await.unwrap());
        let target = format!("/file?token=tok&path={}", form_urlencoded::byte_serialize(path.to_str().unwrap().as_bytes()).collect::<String>());
        for (range, close, want) in [("0-9", false, 0..10u8), ("50-54", false, 50..55), ("90-", true, 90..100)] {
            let close = if close { "Connection: close\r\n" } else { "" };
            let ask = format!("GET {target} HTTP/1.1\r\nHost: x\r\nRange: bytes={range}\r\n{close}\r\n");
            conn.get_mut().write_all(ask.as_bytes()).await.unwrap();
            let (mut head, mut line) = (String::new(), String::new());
            while conn.read_line(&mut line).await.unwrap() > 2 {
                head.push_str(&line);
                line.clear();
            }
            assert!(head.starts_with("HTTP/1.1 206"), "{head}");
            assert_eq!(head.contains("Connection: close"), !close.is_empty(), "{head}");
            let mut body = vec![0; want.len()];
            conn.read_exact(&mut body).await.unwrap();
            assert_eq!(body, want.collect::<Vec<_>>());
        }
        assert_eq!(conn.read(&mut [0; 1]).await.unwrap(), 0, "closed once asked");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A streamed body larger than one read lands whole under its own name, as
    /// the app sends it; a wrong token or a path for a name does not.
    #[tokio::test]
    async fn an_upload_lands_under_uploads() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/upload", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(upload(stream, "tok"));
            }
        });
        let body: Vec<u8> = (0..300_000u32).map(|i| i as u8).collect();
        let post = |token: &'static str, name: &'static str| {
            let (base, body) = (base.clone(), body.clone());
            async move {
                let len = body.len();
                let chunks = futures_util::stream::iter(
                    body.chunks(64 * 1024).map(|c| Ok::<_, std::io::Error>(c.to_vec())).collect::<Vec<_>>(),
                );
                crate::http()
                    .post(base)
                    .query(&[("name", name)])
                    .bearer_auth(token)
                    .header(reqwest::header::CONTENT_LENGTH, len)
                    .body(reqwest::Body::wrap_stream(chunks))
                    .send()
                    .await
                    .unwrap()
            }
        };

        let landed = post("tok", "data.csv").await.text().await.unwrap();
        let uploads = store::get_home_app_dir().await.unwrap().join("attachments/uploads");
        assert!(Path::new(&landed).starts_with(&uploads), "{landed}");
        assert!(Path::new(&landed).ends_with("data.csv"), "{landed}");
        assert_eq!(std::fs::read(&landed).unwrap(), body);
        std::fs::remove_dir_all(Path::new(&landed).parent().unwrap()).ok();

        // Refused before the body is read, and Windows resets a socket closed
        // with unread data, so the client there reads a reset, not the status.
        #[cfg(unix)]
        {
            assert_eq!(post("nope", "data.csv").await.status(), 401);
            assert_eq!(post("tok", "..").await.status(), 400);
        }
    }

    #[test]
    fn a_frame_deflates_only_when_asked_and_large() {
        let big = json!({ "id": 1, "ok": "tool output ".repeat(4000) }).to_string();
        let Message::Binary(bytes) = frame_out(big.clone(), true) else { panic!("a large frame stayed text") };
        assert!(bytes.len() * 10 < big.len(), "{} of {}", bytes.len(), big.len());
        assert_eq!(frame_in(Message::binary(bytes)).as_deref(), Some(big.as_str()));
        assert!(matches!(frame_out(big, false), Message::Text(_)));
        assert!(matches!(frame_out(r#"{"id":1,"ok":null}"#, true), Message::Text(_)));
        assert_eq!(frame_in(Message::binary(b"not deflate".to_vec())), None);

        // A bomb: ~65KB that inflates past the cap is refused, not expanded.
        let Message::Binary(bomb) = frame_out("0".repeat(INFLATED_CAP as usize + 1), true) else { panic!() };
        assert!(bomb.len() < 1 << 20, "{}", bomb.len());
        assert_eq!(frame_in(Message::binary(bomb)), None);
    }

    /// Every client that asks shares one deflated copy, made for the first.
    #[test]
    fn an_event_is_deflated_once_for_every_client() {
        let big = json!({ "event": "agent_event", "payload": "x".repeat(DEFLATE_FLOOR * 2) }).to_string();
        let event = Event::from(big.clone());
        let (first, second) = (event.message(true), event.clone().message(true));
        let (Message::Binary(a), Message::Binary(b)) = (&first, &second) else { panic!("a large event stayed text") };
        assert_eq!(a.as_ptr(), b.as_ptr());
        assert_eq!(frame_in(first).as_deref(), Some(big.as_str()));
        assert_eq!(event.message(false), Message::text(big));

        let small = Event::from(r#"{"event":"session_status"}"#.to_string());
        assert!(matches!(small.message(true), Message::Text(_)));
        assert!(small.packed.get().is_none());
    }

    /// The whole path: a client's hello asks, the writer compresses an event
    /// past the floor, and only that one; one that never asked reads text.
    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn a_client_that_asks_gets_large_events_deflated() {
        for deflate in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}", listener.local_addr().unwrap());
            let hub = Hub::default();
            let served = hub.clone();
            tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.unwrap();
                let sink = Sink::new(|_, _| {});
                connection(tcp, sink, served, "tok", Path::new("/nonexistent"), false).await.ok();
            });
            let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
            ws.send(Message::text(json!({ "v": PROTOCOL, "token": "tok", "deflate": deflate }).to_string()))
                .await
                .unwrap();
            assert!(matches!(ws.next().await, Some(Ok(Message::Text(_)))), "welcome");
            assert!(matches!(ws.next().await, Some(Ok(Message::Text(_)))), "a small snapshot");

            let big = json!({ "event": "agent_event", "payload": "x".repeat(DEFLATE_FLOOR * 2) }).to_string();
            hub.events.send(big.clone().into()).unwrap();
            let frame = ws.next().await.unwrap().unwrap();
            assert_eq!(matches!(frame, Message::Binary(_)), deflate);
            assert_eq!(frame_in(frame).as_deref(), Some(big.as_str()));
        }
    }

    /// Streamed words go to every client but one that says it draws none, so
    /// an app from before the flag still gets them.
    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn only_a_client_that_draws_none_misses_streamed_words() {
        use crate::events::{AgentEventPayload, BlockRef, DeltaEvent};
        let delta = serde_json::to_value(AgentEventPayload::Delta(DeltaEvent::TextDelta {
            block: BlockRef { message_id: "m".into(), index: 0 },
            text: "word".into(),
        }))
        .unwrap();
        for (asked, wanted) in [(None, true), (Some(true), true), (Some(false), false)] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}", listener.local_addr().unwrap());
            let hub = Hub::default();
            let served = hub.clone();
            tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.unwrap();
                connection(tcp, Sink::new(|_, _| {}), served, "tok", Path::new("/nonexistent"), false).await.ok();
            });
            let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
            let mut hello = json!({ "v": PROTOCOL, "token": "tok" });
            if let Some(asked) = asked {
                hello["deltas"] = asked.into();
            }
            ws.send(Message::text(hello.to_string())).await.unwrap();
            for _ in ["welcome", "snapshot"] {
                ws.next().await.unwrap().unwrap();
            }

            hub.publish("agent_event", &json!({ "id": "1", "payload": delta }));
            hub.publish("agent_event", &json!({ "id": "2", "payload": { "type": "assistant_text", "text": "word" } }));
            let frame: Value = serde_json::from_str(&frame_in(ws.next().await.unwrap().unwrap()).unwrap()).unwrap();
            assert_eq!(frame["payload"]["id"], if wanted { "1" } else { "2" }, "{asked:?}");
        }
    }

    #[cfg(feature = "desktop")]
    type Client = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

    /// A client of `hub`'s past its welcome and snapshot, having said `hello`.
    #[cfg(feature = "desktop")]
    async fn client_of(hub: &Hub, hello: Value) -> Client {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let served = hub.clone();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            connection(tcp, Sink::new(|_, _| {}), served, "tok", Path::new("/nonexistent"), false).await.ok();
        });
        let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        let mut first = json!({ "v": PROTOCOL, "token": "tok" });
        first.as_object_mut().unwrap().extend(hello.as_object().unwrap().clone());
        ws.send(Message::text(first.to_string())).await.unwrap();
        for _ in ["welcome", "snapshot"] {
            ws.next().await.unwrap().unwrap();
        }
        ws
    }

    /// Says which chats are open and reads to the answer, naming the events met
    /// on the way.
    #[cfg(feature = "desktop")]
    async fn opens(ws: &mut Client, chats: &[&str]) -> Vec<String> {
        let call = json!({ "id": 7, "cmd": "set_open_chats", "args": { "sessions": chats } });
        ws.send(Message::text(call.to_string())).await.unwrap();
        let mut met = Vec::new();
        loop {
            let frame = heard(ws).await;
            if frame["id"] == 7 {
                assert_eq!(frame["ok"], Value::Null, "{frame}");
                return met;
            }
            met.push(named(&frame));
        }
    }

    #[cfg(feature = "desktop")]
    async fn heard(ws: &mut Client) -> Value {
        let frame = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next()).await.expect("a frame");
        serde_json::from_str(&frame_in(frame.unwrap().unwrap()).unwrap()).unwrap()
    }

    /// `chat:what`, words by their text.
    #[cfg(feature = "desktop")]
    fn named(frame: &Value) -> String {
        let (event, body) = (&frame["payload"], &frame["payload"]["payload"]);
        let what = body["text"].as_str().or(body["delta"].as_str()).or(body["type"].as_str()).or(frame["event"].as_str());
        format!("{}:{}", event["sessionId"].as_str().unwrap_or_default(), what.unwrap())
    }

    /// Every event up to the status that ends the test's batch.
    #[cfg(feature = "desktop")]
    async fn until_done(ws: &mut Client, mut met: Vec<String>) -> Vec<String> {
        loop {
            let frame = heard(ws).await;
            if frame.get("id").is_some() {
                continue;
            }
            if frame["event"] == "done" {
                return met;
            }
            met.push(named(&frame));
        }
    }

    #[cfg(feature = "desktop")]
    fn say(hub: &Hub, chat: &str, payload: Value) {
        hub.publish("agent_event", &json!({ "id": "e", "sessionId": chat, "subagent": null, "payload": payload }));
    }

    #[cfg(feature = "desktop")]
    fn starts(hub: &Hub, chat: &str) {
        let block = json!({ "messageId": chat, "index": 0 });
        say(hub, chat, json!({ "type": "delta", "delta": "block_start", "block": block, "blockType": { "type": "text" } }));
    }

    #[cfg(feature = "desktop")]
    fn writes(hub: &Hub, chat: &str, text: &str) {
        let block = json!({ "messageId": chat, "index": 0 });
        say(hub, chat, json!({ "type": "delta", "delta": "text_delta", "block": block, "text": text }));
    }

    /// Two clients of one server each get their own open chats' words and
    /// everything else at once and in order; one that never says gets it all.
    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn each_client_gets_the_words_of_its_own_open_chats() {
        let hub = Hub::default();
        let mut one = client_of(&hub, json!({})).await;
        let mut two = client_of(&hub, json!({})).await;
        let mut older = client_of(&hub, json!({})).await;
        let mut none = client_of(&hub, json!({ "deltas": false })).await;
        assert!(opens(&mut one, &["a"]).await.is_empty());
        assert!(opens(&mut two, &["b", "elsewhere"]).await.is_empty());
        for chat in ["a", "b"] {
            say(&hub, chat, json!({ "type": "model_request_started" }));
            starts(&hub, chat);
            writes(&hub, chat, "hi");
            say(&hub, chat, json!({ "type": "usage_update", "reasoningTokens": 3 }));
            say(&hub, chat, json!({ "type": "permission_requested", "requestId": chat }));
        }
        hub.publish("session_status", &json!({ "sessionId": "a", "status": "completed" }));
        hub.publish("done", &Value::Null);

        let a = ["a:model_request_started", "a:block_start", "a:hi", "a:usage_update", "a:permission_requested"];
        let b = a.map(|e| e.replace("a:", "b:"));
        let status = "a:session_status";
        assert_eq!(until_done(&mut one, vec![]).await, [&a[..], &["b:permission_requested", status]].concat());
        let mut theirs = vec!["a:permission_requested".to_string()];
        theirs.extend(b.clone());
        theirs.push(status.into());
        assert_eq!(until_done(&mut two, vec![]).await, theirs);
        let mut all: Vec<String> = a.iter().map(|e| e.to_string()).collect();
        all.extend(b);
        all.push(status.into());
        assert_eq!(until_done(&mut older, vec![]).await, all);
        all.retain(|e| !e.ends_with(":block_start") && !e.ends_with(":hi"));
        assert_eq!(until_done(&mut none, vec![]).await, all);
    }

    /// Opened mid-block, a chat gets the block whole and then the rest of it,
    /// each word once; opened again after a while away, whole again.
    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn a_chat_opened_mid_block_is_sent_its_text_so_far() {
        let hub = Hub::default();
        let mut ws = client_of(&hub, json!({})).await;
        let met = opens(&mut ws, &[]).await;
        starts(&hub, "a");
        writes(&hub, "a", "one ");
        writes(&hub, "a", "two ");
        let mut met = [met, opens(&mut ws, &["a"]).await].concat();
        writes(&hub, "a", "three ");
        met.extend(opens(&mut ws, &["b"]).await);
        writes(&hub, "a", "four ");
        met.extend(opens(&mut ws, &["b", "a"]).await);
        // Already open, so nothing is said of it twice.
        met.extend(opens(&mut ws, &["a"]).await);
        writes(&hub, "a", "five");
        hub.publish("done", &Value::Null);
        assert_eq!(until_done(&mut ws, met).await, [
            "a:block_start", "a:one two ", "a:three ", "a:block_start", "a:one two three four ", "a:five"
        ]);

        let mut none = client_of(&hub, json!({ "deltas": false })).await;
        let met = opens(&mut none, &["a"]).await;
        hub.publish("done", &Value::Null);
        assert!(until_done(&mut none, met).await.is_empty(), "it draws no words");
    }

    #[tokio::test]
    async fn unknown_and_malformed_commands_answer_err() {
        let sink = Sink::new(|_, _| {});
        let err = dispatch("browser_open", Value::Null, sink.clone()).await.unwrap_err();
        assert_eq!(err, Json::from(json!("unknown command browser_open")));
        let err = dispatch("stop_task", json!({ "sessionId": 1 }), sink).await.unwrap_err();
        let err: Value = serde_json::from_str(&err.0).unwrap();
        assert!(err.as_str().unwrap().starts_with("invalid arguments to stop_task"));
    }

    /// `dispatch` sits under every call, a forwarded create's deep stack
    /// included (#1880), so its own frame must stay small in a debug build.
    /// Before the arms were boxed it was 1.2 MB and this overflowed.
    #[test]
    fn dispatch_runs_on_a_small_stack() {
        let answered = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
                runtime.block_on(dispatch("stop_task", json!({ "sessionId": 1 }), Sink::new(|_, _| {})))
            })
            .unwrap()
            .join()
            .unwrap();
        assert!(answered.is_err());
    }

    /// Replies are serialized off the typed result; the JSON must read the same
    /// as the `Value` tree it replaced, key order aside.
    #[test]
    fn a_reply_reads_as_the_value_tree_did() {
        use super::{reply, IntoReply, Json};
        use crate::harness::claude_code::{mapper::Mapper, parser};
        let mut mapper = Mapper::default();
        let events: Vec<_> = include_str!("harness/claude_code/fixtures/complex.jsonl")
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| mapper.map(parser::parse_line(line).unwrap()).unwrap())
            .collect();
        assert!(events.len() > 100);
        let mut item = crate::store::SessionIndexItem::new(
            "s", crate::session::Harness::ClaudeCode, "/p", "/p", None, None, "hi",
            crate::models::ModelId::new("opus"), None, crate::events::ApprovalPolicy::Auto, false, None,
        );
        item.unknown.insert("fromNewerBuild".into(), json!({ "z": 1, "a": [true] }));
        let snapshot = crate::store::SessionSnapshot { index_item: item, events, older_before: Some(7), lite: false };
        let read = |frame: String| serde_json::from_str::<Value>(&frame).unwrap();

        let old = json!({ "id": 3, "ok": serde_json::to_value(Some(&snapshot)).unwrap() }).to_string();
        let new = reply(&json!(3), Ok::<_, String>(Some(&snapshot)).into_reply());
        assert_eq!(read(new), read(old));

        let old = json!({ "id": "x\"y", "err": "no such session" }).to_string();
        assert_eq!(reply(&json!("x\"y"), Err::<(), _>("no such session").into_reply()), old, "byte for byte");
        let old = json!({ "id": 9, "ok": { "b": [1.5, null], "a": "\u{1}\n" } }).to_string();
        assert_eq!(reply(&json!(9), Ok(Json::from(json!({ "b": [1.5, null], "a": "\u{1}\n" })))), old);
    }

    #[test]
    fn an_event_frame_is_what_json_wrote() {
        let payload = json!({ "sessionId": "s", "seq": 4, "payload": { "text": "a\"b", "z": null } });
        let old = json!({ "event": "agent_event", "payload": payload }).to_string();
        assert_eq!(super::event_frame("agent_event", &payload), old);
    }
}
