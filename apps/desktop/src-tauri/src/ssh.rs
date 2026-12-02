//! Reaching a remote `dray-serve` through the reader's own SSH login. See
//! SSH-PLAN.md.
//!
//! **The system `ssh`, never a library.** It reads the reader's config, keys,
//! agent and `known_hosts`, so host keys are checked exactly as they would be
//! in a terminal and Dray stores nothing but the destination.

use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};
use ts_rs::TS;

const SSH: &str = "/usr/bin/ssh";
const KEYSCAN: &str = "/usr/bin/ssh-keyscan";
const KEYGEN: &str = "/usr/bin/ssh-keygen";

/// The machine logging in, in a failure's words: a Linux server runs this too.
pub(crate) const HERE: &str = if cfg!(target_os = "macos") { "This Mac" } else { "This machine" };
/// `HERE` mid-sentence, for the app's own server and boat errors.
#[cfg(feature = "desktop")]
pub(crate) const HERE_MID: &str = if cfg!(target_os = "macos") { "this Mac" } else { "this machine" };

/// Where `dray-serve` listens on the server, as `dray setup` leaves it.
const REMOTE_PORT: u16 = dray_proto::SERVE_PORT;

/// The longest line the script is read for, and the most of `dray service
/// start`'s output kept. A server on the far side of a network decides what
/// it sends, and an unbounded `read_line` would grow until the app fell over.
const MAX_READ: usize = 4096;

/// A whole connect: login, script, `dray service start`'s own 1.5s check.
const OPEN: Duration = Duration::from_secs(45);

const INSTALLER: &str = "https://www.drayhq.com/install.sh";

/// An install over a login: a package manager and five vendor scripts.
const INSTALLING: Duration = Duration::from_secs(30 * 60);

/// Where `dray setup` puts agents (the CLI's `HOME_BIN_DIRS`). A non-login
/// `ssh host cmd` reads no `.profile`, so none of these are on its `PATH`.
const AGENT_DIRS: &str =
    "$HOME/.local/bin:$HOME/.grok/bin:$HOME/.pi/agent/bin:$HOME/.bun/bin:$HOME/.npm-global/bin";

/// What the reader typed, kept as typed: a `~/.ssh/config` alias stays an
/// alias, so every `ssh` here resolves it the way their terminal does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub dest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

impl Target {
    /// `ssh`'s own arguments for this target, ending in the destination.
    fn args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(port) = self.port {
            args.extend(["-p".into(), port.to_string()]);
        }
        args.extend(["--".into(), self.dest.clone()]);
        args
    }

    /// The machine without the user, which is how a sentence names it.
    pub fn host(&self) -> &str {
        self.dest.rsplit('@').next().unwrap_or(&self.dest)
    }

    /// The line the reader would type, which is how a row names the server.
    pub fn line(&self) -> String {
        match self.port {
            Some(port) => format!("ssh -p {port} {}", self.dest),
            None => format!("ssh {}", self.dest),
        }
    }

    fn copy_id(&self) -> String {
        match self.port {
            Some(port) => format!("ssh-copy-id -p {port} {}", self.dest),
            None => format!("ssh-copy-id {}", self.dest),
        }
    }
}

/// Reads `ssh user@host`, `ssh -p 2222 alias`, or the same without `ssh`.
/// Every other option is refused: it belongs under a `Host` in the reader's
/// config, which every `ssh` this app runs reads anyway.
pub fn parse(line: &str) -> Result<Target, String> {
    let mut words = line.split_whitespace().peekable();
    if words.peek() == Some(&"ssh") {
        words.next();
    }
    let (mut dest, mut port) = (None, None);
    while let Some(word) = words.next() {
        let number = if word == "-p" {
            Some(words.next().ok_or("-p needs a port")?)
        } else {
            word.strip_prefix("-p").filter(|_| word.len() > 2)
        };
        if let Some(number) = number {
            port = Some(number.parse::<u16>().map_err(|_| format!("{number} is not a port"))?);
        } else if word.starts_with('-') {
            return Err(format!(
                "Only -p is understood here. Put {word} under a Host in ~/.ssh/config and use that name."
            ));
        } else if dest.replace(word).is_some() {
            return Err("Only one address, please: ssh user@address".into());
        }
    }
    let dest = dest.ok_or("Paste the line you use to log in: ssh user@address")?;
    // No shell sees it, so only `ssh` parsing it as something else matters.
    if !dest.chars().all(|c| c.is_ascii_alphanumeric() || "@._-:[]%".contains(c)) {
        return Err(format!("{dest} is not an address"));
    }
    // Kept even when 22: it overrides a `Port` the reader's config sets.
    Ok(Target { dest: dest.to_string(), port })
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// `ssh` is logging in.
    Connecting,
    /// Logged in; looking for Dray and its token.
    Finding,
    /// The server was stopped, and `dray service start` is running.
    Starting,
}

/// What the reader can do about a failure, drawn beside its sentence.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fix {
    /// A line to run in the reader's own terminal.
    Copy { command: String },
    /// SSH has never met this server: show its key and ask.
    #[serde(rename_all = "camelCase")]
    TrustHost { host: String, key_type: String, fingerprint: String },
    /// Dray is not on the server: the app can install it over the login.
    Install,
    /// The server's quick tunnel restarted under a new address, which only
    /// the reader can bring here; the token is kept.
    NewAddress,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub message: String,
    pub fix: Option<Fix>,
    /// Trying again on its own would not help: a key, a host key, an install.
    /// A refused key retried every few seconds is also what fail2ban bans.
    #[serde(skip)]
    pub permanent: bool,
}

impl Failure {
    fn new(message: impl Into<String>, fix: Option<Fix>, permanent: bool) -> Self {
        Failure { message: message.into(), fix, permanent }
    }
}

/// A live login carrying the forward. Dropping it kills `ssh`, which closes the
/// forwarded socket, which is how the connection on top of it learns.
pub struct Tunnel {
    child: Child,
    // Held open: the remote script ends in `exec cat`, which exits on EOF.
    _stdin: ChildStdin,
    _stdout: BufReader<ChildStdout>,
    pub port: u16,
    pub token: String,
    /// The server's Remote access address, where it is on there.
    pub address: Option<String>,
    /// Remote access is on there but its tunnel has not attached yet, so no
    /// `address` says nothing about the one last read.
    pub address_coming: bool,
    /// The sandbox id this machine reports. Its own say-so: see `servers.rs`.
    pub boat: Option<String>,
    stderr: Arc<Mutex<String>>,
}

impl Tunnel {
    /// Whether `ssh` is still up, and with it the forward.
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// ssh's last word, for a connection that dropped while this was up — a
    /// refused forward, a dead link.
    pub fn said(&self) -> Option<String> {
        last_line(&self.stderr.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// A login whose `ssh` is a `cat` that stays up, its forward said to be at
    /// `port`, for tests of a kept login gone stale.
    #[cfg(test)]
    pub fn standing_in(port: u16) -> Tunnel {
        let mut child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let (stderr, _) = drain_stderr(&mut child);
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Tunnel { child, _stdin: stdin, _stdout: stdout, port, token: "t".into(), address: None, address_coming: false, boat: None, stderr }
    }
}

/// The script the login runs. Single-quoted whole by the caller, so it holds no
/// single quote and no backslash: the reader's login shell parses that quoting
/// first, and fish reads backslashes inside single quotes where sh does not.
const SCRIPT: &str = concat!(
    "PATH=\"$HOME/.local/bin:$PATH\"; echo DRAY-SSH hello; ",
    "command -v dray >/dev/null 2>&1 || { echo DRAY-SSH missing; exit 0; }; ",
    // A login with no logind session names no runtime dir, and systemctl then
    // cannot see the user manager linger keeps running.
    "[ -n \"$XDG_RUNTIME_DIR\" ] || [ ! -d /run/systemd/system ] || export XDG_RUNTIME_DIR=/run/user/$(id -u); ",
    "start() { echo DRAY-SSH starting; if ! out=$(dray service start 2>&1); then echo DRAY-SSH failed; echo \"$out\"; exit 0; fi; }; ",
    "if [ -d /run/systemd/system ]; then ",
    "if ! systemctl --user is-active --quiet dray 2>/dev/null && systemctl --user show-environment >/dev/null 2>&1; then start; fi; ",
    // No systemd to keep it up (a container, some VMs), so after a reboot or a
    // crash nothing has restarted it: alive is the pid `serve-port` names still
    // being a Dray server, as `dray server status` reads it there. `dray` too,
    // for a Linux app's own server. macOS is launchd's, never started from here.
    "elif [ \"$(uname)\" = Linux ]; then pid=$(sed -n 3p \"$HOME/.dray/serve-port\" 2>/dev/null); ",
    "case \"$(cat /proc/${pid:-0}/comm 2>/dev/null)\" in dray|dray-serve) ;; *) start;; esac; fi; ",
    "[ -r \"$HOME/.dray/serve-token\" ] || { echo DRAY-SSH notoken; exit 0; }; ",
    "if [ -r \"$HOME/.dray/tunnel-url\" ]; then echo \"DRAY-SSH tunnel $(cat \"$HOME/.dray/tunnel-url\")\"; ",
    // The dot stands for a double quote.
    "elif grep -q \"remoteAccess.: *true\" \"$HOME/.dray/settings.json\" 2>/dev/null; then echo DRAY-SSH tunnel-coming; fi; ",
    // A boat sandbox says which one it is. Read off the login, not the server, so
    // a server too old to know about boat is recognised all the same.
    "[ -z \"$BOAT_ID\" ] || echo \"DRAY-SSH boat $BOAT_ID\"; ",
    "echo \"DRAY-SSH token $(cat \"$HOME/.dray/serve-token\")\"; exec cat",
);

/// Logs in, makes sure the server is up, reads its token and forwards a free
/// local port to it. `stage` hears each step as it happens.
pub async fn open(target: &Target, stage: impl Fn(Stage)) -> Result<Tunnel, Failure> {
    stage(Stage::Connecting);
    let port = free_port().map_err(|e| Failure::new(format!("no free local port: {e}"), None, false))?;
    let mut child = Command::new(SSH)
        .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "ExitOnForwardFailure=yes"])
        .args(["-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3"])
        .args(["-L", &format!("127.0.0.1:{port}:127.0.0.1:{REMOTE_PORT}")])
        .args(target.args())
        .arg(format!("sh -c '{SCRIPT}'"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Failure::new(format!("could not run ssh: {e}"), None, true))?;

    let (stderr, _) = drain_stderr(&mut child);
    let stdin = child.stdin.take().expect("piped");
    let mut stdout = BufReader::new(child.stdout.take().expect("piped"));

    let mut address = None;
    let mut address_coming = false;
    let mut boat = None;
    let script = async {
        let mut bytes = Vec::new();
        let mut failed: Option<String> = None;
        loop {
            bytes.clear();
            // Bytes, not `read_line`, as in `run` below: a dotfile echoing one
            // byte that is not UTF-8 is an error there, and read as ssh exiting.
            let read = (&mut stdout).take(MAX_READ as u64).read_until(b'\n', &mut bytes).await.unwrap_or(0);
            if read == 0 {
                return Err(failed);
            }
            if read == MAX_READ && !bytes.ends_with(b"\n") {
                return Ok(Err("oversize"));
            }
            let line = String::from_utf8_lossy(&bytes);
            let said = line.trim_end();
            if let Some(out) = failed.as_mut() {
                if out.len() < MAX_READ {
                    out.push_str(said);
                    out.push('\n');
                }
                continue;
            }
            match said.strip_prefix("DRAY-SSH ") {
                Some("hello") => stage(Stage::Finding),
                Some("starting") => stage(Stage::Starting),
                Some("missing") => return Ok(Err("missing")),
                Some("notoken") => return Ok(Err("notoken")),
                Some("failed") => failed = Some(String::new()),
                Some("tunnel-coming") => address_coming = true,
                Some(rest) => {
                    // An empty token file says `token ` and nothing after,
                    // and the trim above has taken that space: answered here
                    // as an empty token, which is "never run there" below,
                    // rather than waited on until the timeout.
                    if rest == "token" {
                        return Ok(Ok(String::new()));
                    }
                    if let Some(token) = rest.strip_prefix("token ") {
                        return Ok(Ok(token.trim().to_string()));
                    }
                    if let Some(id) = rest.strip_prefix("boat ") {
                        boat = Some(id.trim().to_string());
                    }
                    if let Some(url) = rest.strip_prefix("tunnel ") {
                        let url = url.trim();
                        address = url.starts_with("https://").then(|| url.to_string());
                    }
                }
                // Whatever a dotfile echoes on login.
                None => {}
            }
        }
    };
    let outcome = tokio::time::timeout(OPEN, script).await;
    let host = target.host();
    match outcome {
        Ok(Ok(Ok(token))) if !token.is_empty() => {
            Ok(Tunnel { child, _stdin: stdin, _stdout: stdout, port, token, address, address_coming, boat, stderr })
        }
        Ok(Ok(Ok(_) | Err("notoken"))) => Err(Failure::new(
            format!("Dray is on {host} but its server has never run there."),
            Some(Fix::Copy { command: "dray service start".into() }),
            true,
        )),
        Ok(Ok(Err("oversize"))) => Err(Failure::new(
            format!("{host} answered with something that is not Dray."),
            None,
            true,
        )),
        Ok(Ok(Err(_))) => Err(Failure::new(
            format!("Dray isn't installed on {host}."),
            Some(Fix::Install),
            true,
        )),
        Ok(Err(Some(out))) => Err(Failure::new(
            format!("Could not start the server on {host}: {}", out.trim()),
            None,
            true,
        )),
        Ok(Err(None)) => {
            // ssh exited before the script said anything useful: read why.
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            // The reader task may still hold the last chunk.
            tokio::time::sleep(Duration::from_millis(50)).await;
            let said = stderr.lock().unwrap_or_else(|e| e.into_inner()).clone();
            Err(classify(&said, target).await)
        }
        Err(_) => Err(Failure::new(format!("{host} did not answer in time"), None, false)),
    }
}

/// Reads why `ssh` gave up, in its own words.
async fn classify(stderr: &str, target: &Target) -> Failure {
    let host = target.host();
    if stderr.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        let command = match resolve(target).await {
            Ok(resolved) => forget_key_line(&resolved).await,
            Err(_) => format!("ssh-keygen -R {}", crate::apps::sh_quote(host)),
        };
        return Failure::new(
            format!(
                "{host} is answering with a different host key than last time. That can mean \
                 someone is in the middle, or that its address now belongs to another machine. \
                 If you know why it changed, remove the old key and try again:"
            ),
            Some(Fix::Copy { command }),
            true,
        );
    }
    if stderr.contains("Host key verification failed") {
        return match scan(target).await {
            Ok(key) => Failure::new(
                format!("{HERE} has never connected to {host}."),
                Some(Fix::TrustHost { host: key.host, key_type: key.key_type, fingerprint: key.fingerprint }),
                true,
            ),
            Err(e) => Failure::new(format!("{HERE} has never connected to {host}, and {e}"), None, true),
        };
    }
    if stderr.contains("Permission denied") {
        return Failure::new(
            format!("{host} wants a password. Set up a key first, then try again:"),
            Some(Fix::Copy { command: target.copy_id() }),
            true,
        );
    }
    let said = last_line(stderr).unwrap_or_else(|| "ssh exited".into());
    Failure::new(format!("Could not reach {host}: {said}"), None, false)
}

/// The line that removes a server's key from the file ssh actually keeps it
/// in. Without `-f`, `ssh-keygen -R` edits only the default `known_hosts`, so
/// it changes nothing for a key pinned by `UserKnownHostsFile`.
async fn forget_key_line(resolved: &Resolved) -> String {
    let name = resolved.known_as();
    let mut file = &resolved.known_hosts[0];
    for candidate in &resolved.known_hosts {
        if lists_key(candidate, &name).await {
            file = candidate;
            break;
        }
    }
    let (name, file) = (crate::apps::sh_quote(&name), crate::apps::sh_quote(&file.to_string_lossy()));
    format!("ssh-keygen -R {name} -f {file}")
}

/// Whether a known-hosts file holds a key under `name`, hashed entries included.
async fn lists_key(file: &std::path::Path, name: &str) -> bool {
    Command::new(KEYGEN)
        .args(["-F", name, "-f"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|status| status.success())
}

/// A local port carrying a dev server on the far side, for the Mac's browser.
/// A login of its own, since nothing here shares one; dropping it kills `ssh`.
pub struct Forward {
    child: Child,
    pub port: u16,
}

impl Forward {
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

/// Forwards a free local port to `localhost:<remote>` on the server. Ready
/// once the local end accepts; `ssh` exiting first says why it could not.
pub async fn forward(target: &Target, remote: u16) -> Result<Forward, String> {
    let port = free_port().map_err(|e| format!("no free local port: {e}"))?;
    let mut child = Command::new(SSH)
        .args(["-N", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "ExitOnForwardFailure=yes"])
        .args(["-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3"])
        // `localhost` rather than 127.0.0.1: sshd tries every address it
        // resolves to, and Vite binds `::1` alone on some machines.
        .args(["-L", &format!("127.0.0.1:{port}:localhost:{remote}")])
        .args(target.args())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("could not run ssh: {e}"))?;
    // Drained for the forward's whole life: a dead dev server makes ssh
    // complain on every connection, and a full pipe would stall the forward.
    let (stderr, drained) = drain_stderr(&mut child);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            return Ok(Forward { child, port });
        }
        if let Ok(Some(_)) = child.try_wait() {
            let _ = tokio::time::timeout(Duration::from_secs(1), drained).await;
            let said = last_line(&stderr.lock().unwrap_or_else(|e| e.into_inner()));
            let said = said.unwrap_or_else(|| "ssh exited".into());
            return Err(format!("Could not forward port {remote} from {}: {said}", target.host()));
        }
        if tokio::time::Instant::now() > deadline {
            return Err(format!("{} did not open port {remote} in time", target.host()));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Reads ssh's stderr until it closes, keeping only the tail, which is all
/// anything reads. The handle finishes when ssh has said its last.
fn drain_stderr(child: &mut Child) -> (Arc<Mutex<String>>, tokio::task::JoinHandle<()>) {
    let stderr = Arc::new(Mutex::new(String::new()));
    let pipe = child.stderr.take();
    let tail = stderr.clone();
    let handle = tokio::spawn(async move {
        let Some(mut pipe) = pipe else { return };
        let mut chunk = [0u8; 1024];
        while let Ok(n @ 1..) = pipe.read(&mut chunk).await {
            let mut said = tail.lock().unwrap_or_else(|e| e.into_inner());
            said.push_str(&String::from_utf8_lossy(&chunk[..n]));
            if said.len() > 8192 {
                let cut = said.len() - 4096;
                let cut = (cut..said.len()).find(|&i| said.is_char_boundary(i)).unwrap_or(0);
                said.drain(..cut);
            }
        }
    });
    (stderr, handle)
}

fn last_line(text: &str) -> Option<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).last().map(str::to_string)
}

fn free_port() -> std::io::Result<u16> {
    // ponytail: the port is free when asked and taken by ssh a moment later; a
    // loser of that race fails on ExitOnForwardFailure and the loop retries.
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// The bits of `ssh -G` that decide how `known_hosts` names a server.
pub(crate) struct Resolved {
    pub(crate) hostname: String,
    pub(crate) port: u16,
    /// `IdentityFile`, in ssh's order.
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    pub(crate) identity: Vec<PathBuf>,
    alias: Option<String>,
    /// `UserKnownHostsFile`, never empty. ssh reads them all and writes to the
    /// first.
    known_hosts: Vec<PathBuf>,
    /// `HostKeyAlgorithms`, in ssh's order of preference.
    algorithms: Vec<String>,
    proxied: bool,
}

impl Resolved {
    /// The name ssh files a key under: the alias if one is set, verbatim on any
    /// port, else the host, as `[host]:port` off 22.
    fn known_as(&self) -> String {
        match &self.alias {
            Some(alias) => alias.clone(),
            None if self.port == 22 => self.hostname.clone(),
            None => format!("[{}]:{}", self.hostname, self.port),
        }
    }
}

pub(crate) async fn resolve(target: &Target) -> Result<Resolved, String> {
    resolve_with(target, None).await
}

/// [`resolve`] against a config file other than the reader's.
pub(crate) async fn resolve_with(target: &Target, config: Option<&std::path::Path>) -> Result<Resolved, String> {
    let mut ssh = Command::new(SSH);
    if let Some(config) = config {
        ssh.arg("-F").arg(config);
    }
    let out = ssh
        .arg("-G")
        .args(target.args())
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| format!("could not run ssh: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(' '))
            .map(str::trim)
            .filter(|v| !v.is_empty() && *v != "none")
            .map(str::to_string)
    };
    let home = std::env::home_dir().ok_or("no home directory")?;
    let expand = |p: &str| match p.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(p),
    };
    let mut known_hosts: Vec<PathBuf> =
        field("userknownhostsfile").unwrap_or_default().split_whitespace().map(expand).collect();
    if known_hosts.is_empty() {
        known_hosts.push(home.join(".ssh/known_hosts"));
    }
    Ok(Resolved {
        hostname: field("hostname").ok_or("ssh could not resolve that name")?,
        port: field("port").and_then(|p| p.parse().ok()).unwrap_or(22),
        identity: text.lines().filter_map(|l| l.strip_prefix("identityfile ")).map(|p| expand(p.trim())).collect(),
        alias: field("hostkeyalias"),
        known_hosts,
        algorithms: field("hostkeyalgorithms").map(|v| v.split(',').map(str::to_string).collect()).unwrap_or_default(),
        proxied: field("proxyjump").is_some() || field("proxycommand").is_some(),
    })
}

struct ScannedKey {
    host: String,
    key_type: String,
    fingerprint: String,
    /// `<type> <base64>`, ready to file under a name.
    key: String,
    resolved: Resolved,
}

/// The server's host key as ssh would pick it — ED25519, then ECDSA, then RSA,
/// OpenSSH's own order — fetched with `ssh-keyscan` and fingerprinted the way
/// ssh's own question prints it.
async fn scan(target: &Target) -> Result<ScannedKey, String> {
    let resolved = resolve(target).await?;
    if resolved.proxied {
        return Err("it is reached through a jump host, which this app cannot check. Connect once with ssh in a terminal.".into());
    }
    let out = Command::new(KEYSCAN)
        .args(["-T", "5", "-p", &resolved.port.to_string(), "--", &resolved.hostname])
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| format!("could not run ssh-keyscan: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let keys: Vec<(&str, &str)> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            parts.next()?;
            Some((parts.next()?, parts.next()?))
        })
        .collect();
    let (kind, blob) = pick_key(&resolved.algorithms, &keys).ok_or(
        "none of its host keys is one your ssh config accepts. Connect once with ssh in a terminal.",
    )?;
    let key = format!("{kind} {blob}");
    let (key_type, fingerprint) = fingerprint(&key).await?;
    Ok(ScannedKey { host: target.host().to_string(), key_type, fingerprint, key, resolved })
}

/// The scanned key ssh will check: the first of its `HostKeyAlgorithms` the
/// server has a key for. Certificate and security-key algorithms name no plain
/// key keyscan returns; every `rsa-sha2-*` signs with an `ssh-rsa` key.
fn pick_key<'a>(algorithms: &[String], keys: &[(&'a str, &'a str)]) -> Option<(&'a str, &'a str)> {
    algorithms
        .iter()
        .filter(|alg| !alg.ends_with("-cert-v01@openssh.com") && !alg.contains("sk-"))
        .map(|alg| if alg.starts_with("rsa-sha2-") { "ssh-rsa" } else { alg.as_str() })
        .find_map(|kind| keys.iter().find(|(k, _)| *k == kind).copied())
}

/// `ssh-keygen -lf -` reads one public key and answers
/// `256 SHA256:… comment (ED25519)`.
pub(crate) async fn fingerprint(key: &str) -> Result<(String, String), String> {
    let printed = pipe(KEYGEN, &["-lf", "-"], &format!("{key}\n")).await?;
    let mut parts = printed.split_whitespace();
    let fingerprint = parts.nth(1).ok_or("ssh-keygen printed no fingerprint")?.to_string();
    let key_type = printed
        .trim()
        .rsplit_once('(')
        .map(|(_, t)| t.trim_end_matches(')').to_string())
        .unwrap_or_default();
    Ok((key_type, fingerprint))
}

async fn pipe(program: &str, args: &[&str], input: &str) -> Result<String, String> {
    use tokio::io::AsyncWriteExt;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not run {program}: {e}"))?;
    let mut stdin = child.stdin.take().expect("piped");
    stdin.write_all(input.as_bytes()).await.map_err(|e| e.to_string())?;
    drop(stdin);
    let out = child.wait_with_output().await.map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Files the server's key in `known_hosts` once the reader said yes to
/// `fingerprint`. The key is fetched again and must still be the one they saw;
/// only that one is written, so ssh then insists on exactly it.
pub async fn trust(target: &Target, fingerprint: &str) -> Result<(), String> {
    let key = scan(target).await?;
    if key.fingerprint != fingerprint {
        return Err(format!(
            "{} answered with a different key ({}) than the one you accepted. Nothing was saved.",
            key.host, key.fingerprint
        ));
    }
    // Unhashed even where `HashKnownHosts` is on: that option decides what ssh
    // writes, and ssh reads both forms.
    let line = format!("{} {}\n", key.resolved.known_as(), key.key);
    let file = &key.resolved.known_hosts[0];
    append(file, &line).map_err(|e| format!("could not write {}: {e}", file.display()))
}

/// Replaces what `before` pinned with `key`, filed the way `after` will look it
/// up. `key` comes from boat's API, never from the connection it will check. No
/// file changes when it is already what ssh holds; answers whether one did.
#[cfg(feature = "desktop")]
pub(crate) async fn pin_key(before: &Resolved, after: &Resolved, key: &str) -> Result<bool, String> {
    let name = after.known_as();
    let file = &after.known_hosts[0];
    let held = std::fs::read_to_string(file).unwrap_or_default();
    if before.known_as() == name && held.lines().any(|l| l == format!("{name} {key}")) {
        return Ok(false);
    }
    // ssh-keygen -R rewrites by rename and handles hashed entries, which reading
    // the lines here would not. Its `.old` copy is the reader's way back.
    for known in &before.known_hosts {
        for stale in [before.known_as(), name.clone()] {
            if lists_key(known, &stale).await {
                let _ = Command::new(KEYGEN).args(["-R", &stale, "-f"]).arg(known).stdin(Stdio::null()).output().await;
            }
        }
    }
    append(file, &format!("{name} {key}\n")).map_err(|e| format!("could not write {}: {e}", file.display()))?;
    Ok(true)
}

fn append(path: &std::path::Path, line: &str) -> std::io::Result<()> {
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(dir) = path.parent() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        builder.mode(0o700);
        builder.create(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path)?;
    // A file whose last line has no newline would have this glued onto it.
    let ends_clean = std::fs::read(path).map(|b| b.last().is_none_or(|&c| c == b'\n')).unwrap_or(true);
    if !ends_clean {
        file.write_all(b"\n")?;
    }
    file.write_all(line.as_bytes())
}

/// A tool `dray setup --install` takes, as a server has it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub found: bool,
}

/// What a server has before Dray is installed on it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct Survey {
    /// `uname -s`. Only Linux runs a server.
    pub os: String,
    pub tools: Vec<Tool>,
    /// Where git is missing and this login has no admin rights to install it:
    /// the line to run as root, the one `dray setup` would print.
    pub git_command: Option<String>,
}

/// `(id, name, bin)` of everything `dray setup --install` takes, in its order.
fn setup_tools() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut tools = vec![("git", "git", "git"), ("gh", "GitHub CLI", "gh")];
    tools.extend(dray_proto::AGENTS.iter().map(|a| (a.id, a.name, a.bin)));
    tools
}

/// Looks at a server with no Dray on it: which tools it has, its package
/// manager, and whether this login can install git.
pub async fn survey(target: &Target) -> Result<Survey, Failure> {
    let tools = setup_tools();
    let bins: Vec<_> = tools.iter().map(|t| t.2).collect();
    let managers: Vec<_> = dray_proto::GIT_INSTALLS.iter().map(|g| g.0).collect();
    let script = format!(
        "PATH=\"{AGENT_DIRS}:$PATH\"; echo DRAY-SSH hello; echo \"os $(uname -s)\"; \
         for b in {}; do command -v $b >/dev/null 2>&1 && echo \"found $b\"; done; \
         for m in {}; do command -v $m >/dev/null 2>&1 && {{ echo \"pm $m\"; break; }}; done; \
         {{ [ \"$(id -u)\" = 0 ] || sudo -n true 2>/dev/null; }} && echo admin; true",
        bins.join(" "),
        managers.join(" "),
    );
    let mut said = Vec::new();
    run(target, &script, Duration::from_secs(30), |line| said.push(line.to_string())).await?;
    let has = |what: &str| said.iter().any(|l| l == what);
    let found = |bin: &str| has(&format!("found {bin}"));
    let os = said.iter().find_map(|l| l.strip_prefix("os ")).unwrap_or_default().to_string();
    let manager = said.iter().find_map(|l| l.strip_prefix("pm "));
    let git_command = (!found("git") && !has("admin"))
        .then(|| dray_proto::GIT_INSTALLS.iter().find(|g| Some(g.0) == manager))
        .flatten()
        .map(|(_, cmd)| format!("sudo sh -c '{cmd}'"));
    Ok(Survey {
        os,
        tools: tools.iter().map(|&(id, name, bin)| Tool { id: id.into(), name: name.into(), found: found(bin) }).collect(),
        git_command,
    })
}

/// Installs Dray and `picks` over the login, then starts the server: the
/// install line with its own setup skipped, since there is no terminal for it
/// to ask in, and `dray setup --install` with the answers instead. Each line of
/// output goes to `line`.
pub async fn install(target: &Target, picks: &[String], mut line: impl FnMut(&str)) -> Result<(), Failure> {
    let tools = setup_tools();
    // These reach a shell.
    if let Some(bad) = picks.iter().find(|p| !tools.iter().any(|t| t.0 == p.as_str())) {
        return Err(Failure::new(format!("{bad} is not something Dray installs"), None, true));
    }
    let install = if picks.is_empty() { String::new() } else { format!(" --install {}", picks.join(",")) };
    let script = format!(
        "PATH=\"{AGENT_DIRS}:$PATH\"; echo DRAY-SSH hello; exec 2>&1; \
         s=$(curl -fsSL {INSTALLER} 2>/dev/null || wget -qO- {INSTALLER} 2>/dev/null) \
         || {{ echo Could not download {INSTALLER}; exit 1; }}; \
         DRAY_UPDATING=1 sh -c \"$s\" && \"$HOME/.local/bin/dray\" setup{install}"
    );
    let mut why = None;
    let ok = run(target, &script, INSTALLING, |text| {
        if let Some(said) = cli_error(text) {
            why = Some(said);
        }
        line(text);
    })
    .await?;
    if ok {
        return Ok(());
    }
    let message = why.unwrap_or_else(|| format!("The install on {} did not finish.", target.host()));
    Err(Failure::new(message, None, false))
}

/// The sentence a failing `dray` ends on, `dray: <why>`, as the reader reads
/// it: what `dray setup` says to do about a server it could not start.
fn cli_error(line: &str) -> Option<String> {
    let why = line.strip_prefix("dray: ")?.trim();
    let mut chars = why.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// Runs `script` over a login with no forward and answers whether it exited 0.
/// The script opens with `DRAY-SSH hello`; what it prints after that goes to
/// `line`, colour codes stripped. A login that never got that far fails the
/// way a connect does.
async fn run(target: &Target, script: &str, limit: Duration, mut line: impl FnMut(&str)) -> Result<bool, Failure> {
    // Quoted whole below, so `SCRIPT`'s rule holds here too.
    debug_assert!(!script.contains(['\'', '\\']), "{script}");
    let mut child = Command::new(SSH)
        .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=10"])
        .args(["-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3"])
        .args(target.args())
        .arg(format!("sh -c '{script}'"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Failure::new(format!("could not run ssh: {e}"), None, true))?;
    let mut pipe = child.stderr.take().expect("piped");
    let stderr = tokio::spawn(async move {
        let mut said = Vec::new();
        let _ = (&mut pipe).take(MAX_READ as u64).read_to_end(&mut said).await;
        // Drained past the cap, or a chatty ssh blocks on a full pipe.
        let _ = tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await;
        String::from_utf8_lossy(&said).into_owned()
    });
    let mut stdout = BufReader::new(child.stdout.take().expect("piped"));
    let work = async {
        let (mut bytes, mut logged_in) = (Vec::new(), false);
        loop {
            bytes.clear();
            // Bytes, not `read_line`: the cap can split a character, which
            // `read_line` reports as an error and would end the read early.
            // A longer line arrives in pieces, which a log can stand.
            if (&mut stdout).take(MAX_READ as u64).read_until(b'\n', &mut bytes).await.unwrap_or(0) == 0 {
                break;
            }
            let text = plain(&String::from_utf8_lossy(&bytes));
            if logged_in {
                line(&text);
            } else {
                logged_in = text == "DRAY-SSH hello";
            }
        }
        (logged_in, child.wait().await.is_ok_and(|s| s.success()))
    };
    let Ok((logged_in, ok)) = tokio::time::timeout(limit, work).await else {
        return Err(Failure::new(format!("{} did not finish in time", target.host()), None, false));
    };
    if !logged_in {
        return Err(classify(&stderr.await.unwrap_or_default(), target).await);
    }
    Ok(ok)
}

/// A line of terminal output as text: the last of what `\r` redrew over it,
/// with colour and cursor codes taken out.
fn plain(line: &str) -> String {
    let line = line.trim_end();
    let mut chars = line.rsplit('\r').next().unwrap_or_default().chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
        } else if chars.next() == Some('[') {
            // A CSI sequence ends at its first byte in @..~.
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
    }
    out
}

/// The `.command` line that opens an interactive login on the server running
/// `command` — a literal from `accounts::auth_options`, never typed text.
pub fn terminal_line(target: &Target, command: &str) -> String {
    use crate::apps::sh_quote;
    let remote = format!("sh -c {}", sh_quote(&format!("PATH=\"{AGENT_DIRS}:$PATH\"; exec {command}")));
    let mut line = String::from("ssh -t");
    for arg in target.args() {
        line.push(' ');
        line.push_str(&sh_quote(&arg));
    }
    line.push(' ');
    line.push_str(&sh_quote(&remote));
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_install_reads_as_the_cli_says_it() {
        assert_eq!(
            cli_error("dray: systemd runs your services only while you are logged in"),
            Some("Systemd runs your services only while you are logged in".into())
        );
        assert_eq!(cli_error("│  dray server status"), None);
        assert_eq!(cli_error("dray: "), None);
    }

    /// Against a real server: `DRAY_SSH_TEST=user@host` and something listening
    /// on `DRAY_SSH_TEST_PORT` there.
    #[tokio::test]
    #[ignore]
    async fn forwards_a_real_dev_server() {
        let target = parse(&std::env::var("DRAY_SSH_TEST").unwrap()).unwrap();
        let remote: u16 = std::env::var("DRAY_SSH_TEST_PORT").unwrap().parse().unwrap();
        let mut forward = forward(&target, remote).await.unwrap();
        let body = crate::http().get(format!("http://localhost:{}/", forward.port)).send().await.unwrap().text().await.unwrap();
        assert!(!body.is_empty());
        assert!(forward.alive());
        println!("forwarded {remote} to localhost:{}: {} bytes", forward.port, body.len());
    }

    #[test]
    fn reads_the_line_a_reader_types() {
        let t = |dest: &str, port| Target { dest: dest.into(), port };
        assert_eq!(parse("ssh root@1.2.3.4").unwrap(), t("root@1.2.3.4", None));
        assert_eq!(parse("  root@1.2.3.4 ").unwrap(), t("root@1.2.3.4", None));
        assert_eq!(parse("ssh -p 2222 me@box").unwrap(), t("me@box", Some(2222)));
        assert_eq!(parse("ssh -p2222 vps").unwrap(), t("vps", Some(2222)));
        assert_eq!(parse("ssh vps -p 22").unwrap(), t("vps", Some(22)));
        assert!(parse("ssh -i key me@box").unwrap_err().contains("~/.ssh/config"));
        assert!(parse("ssh -oProxyCommand=x box").is_err());
        assert!(parse("ssh a b").is_err());
        assert!(parse("ssh").is_err());
        assert!(parse("ssh -p nope box").is_err());
        assert!(parse("ssh box;rm").is_err());
    }

    #[test]
    fn names_the_line_back() {
        assert_eq!(parse("ssh -p 2222 me@box").unwrap().line(), "ssh -p 2222 me@box");
        assert_eq!(parse("me@box").unwrap().copy_id(), "ssh-copy-id me@box");
    }

    /// The script is single-quoted whole for the reader's login shell, which
    /// may be fish: a quote ends it early, a backslash means something there.
    #[test]
    fn script_survives_the_outer_quotes() {
        assert!(!SCRIPT.contains('\''));
        assert!(!SCRIPT.contains('\\'));
    }

    #[tokio::test]
    async fn sorts_ssh_failures() {
        let target = parse("me@box").unwrap();
        let denied = classify("me@box: Permission denied (publickey,password).\n", &target).await;
        assert!(denied.permanent);
        assert_eq!(denied.fix, Some(Fix::Copy { command: "ssh-copy-id me@box".into() }));
        let offline = classify("ssh: connect to host box port 22: Operation timed out\n", &target).await;
        assert!(!offline.permanent);
        assert!(offline.message.ends_with("Operation timed out"));
    }

    #[test]
    fn reads_terminal_output_as_text() {
        assert_eq!(plain("\x1b[32m◇\x1b[0m  Done\n"), "◇  Done");
        assert_eq!(plain("  10%\r 50%\r100%  \r\n"), "100%");
        assert_eq!(plain("\x1b[?25lhi\x1b[?25h"), "hi");
    }

    #[test]
    fn picks_the_key_ssh_will_check() {
        let keys = [("ssh-rsa", "R"), ("ecdsa-sha2-nistp256", "E"), ("ssh-ed25519", "D")];
        let algs = |list: &str| list.split(',').map(str::to_string).collect::<Vec<_>>();
        let default = algs("ssh-ed25519-cert-v01@openssh.com,ssh-ed25519,ecdsa-sha2-nistp256,rsa-sha2-512");
        assert_eq!(pick_key(&default, &keys), Some(("ssh-ed25519", "D")));
        assert_eq!(pick_key(&algs("ecdsa-sha2-nistp256"), &keys), Some(("ecdsa-sha2-nistp256", "E")));
        assert_eq!(pick_key(&algs("rsa-sha2-256"), &keys), Some(("ssh-rsa", "R")));
        assert_eq!(pick_key(&algs("sk-ssh-ed25519@openssh.com"), &keys), None);
    }

    #[test]
    fn files_keys_the_way_ssh_does() {
        let r = |port, alias: Option<&str>| Resolved {
            hostname: "1.2.3.4".into(),
            identity: Vec::new(),
            port,
            alias: alias.map(str::to_string),
            known_hosts: vec![PathBuf::new()],
            algorithms: Vec::new(),
            proxied: false,
        };
        assert_eq!(r(22, None).known_as(), "1.2.3.4");
        assert_eq!(r(2222, None).known_as(), "[1.2.3.4]:2222");
        assert_eq!(r(22, Some("vps")).known_as(), "vps");
        assert_eq!(r(19042, Some("vps")).known_as(), "vps", "ssh looks an alias up with no port");
    }

    /// A key pinned in the second `UserKnownHostsFile` is removed from there,
    /// and the line really removes it: the real `ssh-keygen`, both ways.
    #[tokio::test]
    #[cfg(unix)]
    async fn the_copied_line_clears_the_file_holding_the_key() {
        let dir = std::env::temp_dir().join(format!("dray-known-hosts-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let (first, second) = (dir.join("first"), dir.join("second"));
        let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIN8uxMEcMxyW4rkJ9cFz2rAwpnbcUmqJMiJpWh2eYq5u";
        std::fs::write(&first, format!("other.example {key}\n")).unwrap();
        std::fs::write(&second, format!("[1.2.3.4]:2222 {key}\n")).unwrap();
        let resolved = Resolved {
            hostname: "1.2.3.4".into(),
            identity: Vec::new(),
            port: 2222,
            alias: None,
            known_hosts: vec![first.clone(), second.clone()],
            algorithms: Vec::new(),
            proxied: false,
        };

        let line = forget_key_line(&resolved).await;
        assert!(line.starts_with("ssh-keygen -R '[1.2.3.4]:2222' -f "), "{line}");
        assert!(line.ends_with(&crate::apps::sh_quote(&second.to_string_lossy())), "{line}");

        let ran = std::process::Command::new("sh").args(["-c", &line]).output().unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        assert!(!lists_key(&second, "[1.2.3.4]:2222").await, "the old key is gone");
        assert!(lists_key(&first, "other.example").await, "the other file is untouched");

        // Listed nowhere, as a key in the global file is: the file ssh writes to.
        let line = forget_key_line(&resolved).await;
        assert!(line.ends_with(&crate::apps::sh_quote(&first.to_string_lossy())), "{line}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What the login says about the address, from the real script. The stub
    /// `dray` stands in for `command -v` and for a `dray service start` a
    /// Linux machine with a user systemd would run.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_script_tells_an_attaching_tunnel_from_none() {
        use std::os::unix::fs::PermissionsExt;
        let home = std::env::temp_dir().join(format!("dray-script-{}", uuid::Uuid::new_v4().simple()));
        let (bin, dray) = (home.join(".local/bin"), home.join(".dray"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&dray).unwrap();
        std::fs::write(bin.join("dray"), "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(bin.join("dray"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dray.join("serve-token"), "t\n").unwrap();
        let says = || {
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", SCRIPT])
                .env("HOME", &home)
                .stdin(Stdio::null())
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };

        let off = says();
        assert!(off.contains("DRAY-SSH token t") && !off.contains("tunnel"), "{off}");

        // As the server writes it: pretty-printed.
        std::fs::write(dray.join("settings.json"), "{\n  \"remoteAccess\": true\n}\n").unwrap();
        assert!(says().contains("DRAY-SSH tunnel-coming\n"), "attaching");

        std::fs::write(dray.join("tunnel-url"), "https://a.example\n").unwrap();
        let attached = says();
        assert!(attached.contains("DRAY-SSH tunnel https://a.example\n") && !attached.contains("tunnel-coming"), "{attached}");

        std::fs::remove_file(dray.join("tunnel-url")).unwrap();
        std::fs::write(dray.join("settings.json"), "{\n  \"remoteAccess\": false\n}\n").unwrap();
        assert!(!says().contains("tunnel"), "turned off");
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// `DRAY_TEST_SSH="ssh root@host" cargo test ssh::tests::opens_a_live_tunnel -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn opens_a_live_tunnel() {
        let target = parse(&std::env::var("DRAY_TEST_SSH").expect("DRAY_TEST_SSH")).unwrap();
        let stages = Mutex::new(Vec::new());
        let tunnel = open(&target, |s| stages.lock().unwrap().push(s)).await.map_err(|f| f.message).unwrap();
        assert_eq!(tunnel.token.len(), 64);
        assert_eq!(stages.lock().unwrap()[..2], [Stage::Connecting, Stage::Finding]);
        tokio::net::TcpStream::connect(("127.0.0.1", tunnel.port)).await.expect("forwarded port answers");
    }

    /// A Linux login with no Dray on it, which this installs: `DRAY_TEST_INSTALL="ssh me@host"`,
    /// and `DRAY_TEST_PICKS="git,gh"` for what else to install.
    #[tokio::test]
    #[ignore]
    async fn installs_on_a_live_server() {
        let target = parse(&std::env::var("DRAY_TEST_INSTALL").expect("DRAY_TEST_INSTALL")).unwrap();
        let fix = open(&target, |_| {}).await.err().and_then(|f| f.fix);
        assert_eq!(fix, Some(Fix::Install), "Dray is already there");
        let survey = survey(&target).await.map_err(|f| f.message).unwrap();
        println!("{survey:#?}");
        assert_eq!(survey.os, "Linux");
        let picks: Vec<String> = std::env::var("DRAY_TEST_PICKS")
            .map(|p| p.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect())
            .unwrap_or_default();
        install(&target, &picks, |line| println!("| {line}")).await.map_err(|f| f.message).unwrap();
        let tunnel = open(&target, |_| {}).await.map_err(|f| f.message).unwrap();
        assert_eq!(tunnel.token.len(), 64);
    }

    /// A host `known_hosts` does not list yet — the VPS by a nip.io name works:
    /// `DRAY_TEST_SSH_NEW="root@1.2.3.4.nip.io"`. Removes the key it wrote.
    #[tokio::test]
    #[ignore]
    async fn trusts_a_live_host() {
        let target = parse(&std::env::var("DRAY_TEST_SSH_NEW").expect("DRAY_TEST_SSH_NEW")).unwrap();
        let fix = open(&target, |_| {}).await.err().and_then(|f| f.fix);
        let Some(Fix::TrustHost { fingerprint, .. }) = fix else { panic!("not an unknown host: {fix:?}") };
        assert!(trust(&target, "SHA256:not-it").await.unwrap_err().contains("different key"));
        trust(&target, &fingerprint).await.unwrap();
        let opened = open(&target, |_| {}).await;
        let name = resolve(&target).await.unwrap().known_as();
        Command::new(KEYGEN).args(["-R", &name]).output().await.unwrap();
        assert!(opened.is_ok(), "{:?}", opened.err().map(|f| f.message));
    }

    /// The Sign in line, run with `--version` in place of a login so it ends.
    #[tokio::test]
    #[ignore]
    async fn a_live_terminal_line_finds_agents() {
        let target = parse(&std::env::var("DRAY_TEST_SSH").expect("DRAY_TEST_SSH")).unwrap();
        for agent in ["claude", "codex", "pi", "fx", "grok"] {
            let line = terminal_line(&target, &format!("{agent} --version"));
            let out = Command::new("/bin/sh").args(["-c", &line]).stdin(Stdio::null()).output().await.unwrap();
            println!("{agent}: {} {}", out.status, String::from_utf8_lossy(&out.stdout).trim());
        }
    }

    /// Prints what each line in `DRAY_TEST_SSH_FAILS` (`;`-separated) fails with.
    #[tokio::test]
    #[ignore]
    async fn says_why_live_lines_fail() {
        for line in std::env::var("DRAY_TEST_SSH_FAILS").expect("DRAY_TEST_SSH_FAILS").split(';') {
            match open(&parse(line).unwrap(), |_| {}).await {
                Ok(_) => println!("{line}\n  connected"),
                Err(f) => println!("{line}\n  {} | permanent={} | {:?}", f.message, f.permanent, f.fix),
            }
        }
    }

    #[test]
    fn a_terminal_login_finds_the_agent() {
        let line = terminal_line(&parse("ssh -p 2222 me@box").unwrap(), "claude auth login");
        assert!(line.starts_with("ssh -t '-p' '2222' '--' 'me@box' "), "{line}");
        assert!(line.contains("exec claude auth login"), "{line}");
    }
}
