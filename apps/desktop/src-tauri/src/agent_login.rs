//! Signs an agent in on this server, through the agent's own login (#1862):
//! Claude Code's `claude auth login`, Codex's device code, `gh`'s web flow,
//! and each other agent's own, the commands Boat's `login.sh` runs.
//! Each runs here in a pseudo-terminal, since they draw nothing without one.
//! The reader gets the link (and the code to type there, for Codex and gh);
//! for Claude, the code they paste back is typed in. **Each CLI writes its
//! own credential to its own store on this machine, and Dray never reads,
//! copies, sends or logs it**: Anthropic's terms forbid a third party storing
//! or moving a Claude subscription login, and the CLIs' output holds none.
//! What the terminal draws is held in memory for the sign-in alone.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;

use crate::analytics::OnboardingStep;
use crate::harness::Harness;
use crate::install_error::{self, ErrorKind, InstallStep};

/// One sign-in in flight. Only one: a second start ends the first.
struct Run {
    child: Box<dyn Child + Send + Sync>,
    /// When it started: Antigravity's sign-in is a file written after it.
    started: std::time::SystemTime,
    writer: Box<dyn Write + Send>,
    out: Arc<Mutex<String>>,
    // Held: dropping the master hangs the child up.
    _master: Box<dyn MasterPty + Send>,
}

static RUN: Mutex<Option<(Agent, Run)>> = Mutex::new(None);

/// How many times a sign-in was cancelled. One starting, or checking a code,
/// is out of [`RUN`] where [`cancel`] can't reach it, so it reads this and
/// ends itself.
static CANCELS: AtomicU64 = AtomicU64::new(0);
const CANCELLED: &str = "The sign-in was cancelled.";
const ENDED_EARLY: &str = "The sign-in ended. Start again.";

fn cancels() -> u64 {
    CANCELS.load(Ordering::SeqCst)
}

/// How long an agent gets to draw its link. A gh just installed is slow the
/// first time, since Windows scans it whole before it runs.
const URL_WAIT: Duration = Duration::from_secs(90);

/// The pauses between tries at a code while the network is away: brief where
/// the reader just pressed the button, longer where a code they were already
/// typing was lost to a dropped connection.
const FIRST_TRIES: &[u64] = &[2, 4];
const AGAIN_TRIES: &[u64] = &[2, 5, 10, 15, 20];

/// A terminal's "where is the cursor" query (DSR 6).
const CURSOR_ASK: &str = "\x1b[6n";
const CODE_WAIT: Duration = Duration::from_secs(60);
/// How long one [`wait`] holds before answering "not yet"; the app asks again.
const POLL: Duration = Duration::from_secs(20);
const RETRY: &str = "Press Enter to retry";
const GH_DEVICE: &str = "https://github.com/login/device";
/// What a gh from before 2023 waits on, prompts off or not, and names no link.
const GH_ENTER: &str = "Press Enter to open";

/// The agents this signs in, each by its own login.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Agent {
    Claude,
    Codex,
    Gh,
    Grok,
    Fx,
    Pi,
    Omp,
    OpenCode,
    Antigravity,
}

impl Agent {
    fn parse(name: &str) -> Result<Self> {
        Ok(match name {
            "claude" => Agent::Claude,
            "codex" => Agent::Codex,
            "gh" => Agent::Gh,
            "grok" => Agent::Grok,
            "fx" => Agent::Fx,
            "pi" => Agent::Pi,
            "omp" => Agent::Omp,
            "opencode" => Agent::OpenCode,
            "antigravity" => Agent::Antigravity,
            other => bail!("{other} has no sign-in here."),
        })
    }

    /// The agent behind it; gh is no agent.
    fn harness(self) -> Option<Harness> {
        Some(match self {
            Agent::Claude => Harness::ClaudeCode,
            Agent::Codex => Harness::Codex,
            Agent::Gh => return None,
            Agent::Grok => Harness::Grok,
            Agent::Fx => Harness::Fx,
            Agent::Pi => Harness::Pi,
            Agent::Omp => Harness::Omp,
            Agent::OpenCode => Harness::OpenCode,
            Agent::Antigravity => Harness::Antigravity,
        })
    }

    fn label(self) -> &'static str {
        match self.harness() {
            Some(harness) => harness.label(),
            None => "GitHub",
        }
    }

    /// Each login as Boat's `login.sh` runs it, so the two never disagree.
    fn args(self) -> &'static [&'static str] {
        match self {
            // Claude's subscription login: the link, then a code to paste.
            Agent::Claude => &["auth", "login"],
            Agent::Codex => &["login", "--device-auth"],
            // `workflow` beyond gh's defaults, or GitHub refuses an agent's push to CI files.
            Agent::Gh => &["auth", "login", "--hostname", "github.com", "--git-protocol", "https", "--web", "--scopes", "workflow"],
            Agent::Grok => &["login", "--device-auth"],
            // Vercel AI Gateway, fx's own default.
            Agent::Fx => &["login", "vercel"],
            // A ChatGPT subscription by device code, the one way in both take headless.
            Agent::Pi => &["auth", "login", "openai-codex", "--no-browser"],
            // The same subscription by omp's own device flow.
            Agent::Omp => &["login", "openai-codex-device"],
            Agent::OpenCode => &["auth", "login", "openai", "--method", "chatgpt-headless"],
            // No login subcommand: bare, agy asks how to sign in first.
            Agent::Antigravity => &[],
        }
    }

    /// Whether `url` is this login's own page, not a docs link it also prints.
    fn is_its_link(self, url: &str) -> bool {
        match self {
            Agent::Claude => url.contains("oauth/authorize?"),
            Agent::Codex | Agent::Pi | Agent::Omp | Agent::OpenCode => url.starts_with("https://auth.openai.com/"),
            Agent::Gh => url.starts_with(GH_DEVICE),
            Agent::Grok => url.starts_with("https://accounts.x.ai/"),
            Agent::Fx => url.starts_with("https://vercel.com/oauth/device"),
            Agent::Antigravity => url.starts_with("https://accounts.google.com/o/oauth2/auth"),
        }
    }

    /// The page hands back a code to paste here, rather than taking one.
    fn takes_code(self) -> bool {
        matches!(self, Agent::Claude | Agent::Antigravity)
    }
}

/// Where agy keeps its Google sign-in. It goes on to its own first-run screens
/// once signed in, so this file, fresh since the sign-in started, is the end.
fn agy_token() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join(".gemini/antigravity-cli/antigravity-oauth-token"))
}

fn agy_signed_in_since(started: std::time::SystemTime) -> bool {
    agy_token()
        .and_then(|path| std::fs::metadata(path).ok())
        .filter(|meta| meta.len() > 0)
        .and_then(|meta| meta.modified().ok())
        .is_some_and(|modified| modified >= started)
}

#[derive(Serialize)]
pub struct LoginStart {
    url: String,
    /// The code the reader types at `url`: Codex's and gh's device codes.
    /// Claude's flow is the other way round, its code pasted back here.
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}

/// Text as the terminal would show it: escape sequences gone, an OSC 8 link
/// reduced to its text.
fn plain(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match chars.next() {
            // CSI: parameters, then one final byte in @..~. Ink draws the
            // spaces between words as cursor moves right (C) or to a column
            // (G), so those read as one space.
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        if (c == 'C' || c == 'G') && !out.ends_with([' ', '\n']) {
                            out.push(' ');
                        }
                        break;
                    }
                }
            }
            // OSC: up to BEL or ESC \.
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The first `https://` link in `raw` that `wanted` accepts. Read off the raw
/// output, whose OSC 8 link carries it whole even where the drawn text wraps.
fn find_link(raw: &str, wanted: impl Fn(&str) -> bool) -> Option<String> {
    let mut from = 0;
    while let Some(i) = raw[from..].find("https://") {
        let start = from + i;
        let end = raw[start..]
            .find(|c: char| c.is_whitespace() || c == '\x07' || c == '\x1b' || c == '"')
            .map_or(raw.len(), |e| start + e);
        let url = &raw[start..end];
        if wanted(url) {
            return Some(url.to_string());
        }
        from = end;
    }
    None
}

/// A device code as Codex and gh draw it: two groups of four or more capitals
/// and digits around a dash, on a line of its own or after a colon.
fn find_device_code(text: &str) -> Option<String> {
    // gh 2.107 puts it in brackets: "One-time code (1A2B-3C4D) copied to clipboard".
    text.split(|c: char| c.is_whitespace() || matches!(c, ':' | '(' | ')')).find_map(|word| {
        let (a, b) = word.split_once('-')?;
        let part = |p: &str| (4..=6).contains(&p.len()) && p.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        (part(a) && part(b)).then(|| word.to_string())
    })
}

/// What the agent drew once it is ready for the reader: its link, and for a
/// device flow the code that goes with it.
fn ready(agent: Agent, raw: &str) -> Option<LoginStart> {
    match agent {
        Agent::Claude => find_link(raw, |u| agent.is_its_link(u)).map(|url| LoginStart { url, code: None }),
        Agent::Antigravity => {
            find_link(&plain(raw), |u| agent.is_its_link(u)).map(|url| LoginStart { url, code: None })
        }
        _ => {
            let text = plain(raw);
            let code = find_device_code(&text)?;
            let url = match find_link(&text, |u| agent.is_its_link(u)) {
                None if agent == Agent::Gh && text.contains(GH_ENTER) => GH_DEVICE.to_string(),
                url => url?,
            };
            Some(LoginStart { url: url.trim_end_matches(['.', ',']).to_string(), code: Some(code) })
        }
    }
}

/// What Claude says when it refuses a code: its error, up to the prompt to
/// retry, which it waits on rather than exiting.
fn refusal(text: &str) -> Option<String> {
    let at = text.find(RETRY)?;
    let before = &text[..at];
    let from = before.rfind("rror").and_then(|e| before[..e].rfind('\n').map(|n| n + 1)).unwrap_or(0);
    let words = before[from..].split_whitespace().collect::<Vec<_>>().join(" ");
    let words = words.trim_start_matches(|c: char| !c.is_alphanumeric());
    Some(if words.is_empty() { "Claude didn't accept that code.".into() } else { words.to_string() })
}

/// The login's last words, where it ended some other way: the newest line
/// that says something, the code the reader pasted aside.
fn last_words(text: &str, code: Option<&str>, agent: Agent) -> String {
    // A refused flag comes ahead of a page of usage, whose last line says nothing.
    if let Some(refused) = text.lines().map(str::trim).find(|l| l.starts_with("unknown flag")) {
        return refused.to_string();
    }
    text.lines()
        .map(str::trim)
        .filter(|l| l.chars().any(char::is_alphanumeric))
        .filter(|l| code.is_none_or(|c| !l.contains(c)))
        .filter(|l| !l.starts_with("Paste code"))
        // gh's notices, a tip on every start among them: never why it ended.
        .filter(|l| agent != Agent::Gh || !l.starts_with('!'))
        .next_back()
        .map(str::to_string)
        .unwrap_or_else(|| format!("{} didn't answer.", agent.label()))
}

fn end(run: Option<(Agent, Run)>) {
    if let Some((_, mut run)) = run {
        let _ = run.child.kill();
        let _ = run.child.wait();
    }
}

fn take() -> Option<(Agent, Run)> {
    RUN.lock().unwrap().take()
}

/// When the sign-in still open here started, which holds the machine awake
/// ([`crate::idle`]). Read without waiting: a poll holding the lock reads as none.
pub fn running_since() -> Option<std::time::SystemTime> {
    RUN.try_lock().ok()?.as_ref().map(|(_, run)| run.started)
}

fn put(agent: Agent, run: Run) {
    *RUN.lock().unwrap() = Some((agent, run));
}

/// [`put`], unless a cancel found nothing here while `run` was out: looked
/// for on both sides, as one can land in between.
fn put_unless_cancelled(agent: Agent, run: Run, since: u64) -> Result<()> {
    if cancels() != since {
        end(Some((agent, run)));
        bail!(CANCELLED);
    }
    put(agent, run);
    if cancels() != since {
        end(take());
        bail!(CANCELLED);
    }
    Ok(())
}

/// The `gh` to sign in: never Dray Cloud's shim, which hands a run the
/// machine's own token and would have `gh` refuse to log in over it.
async fn real_gh() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut found = std::env::split_paths(&path).map(|dir| dir.join("gh")).filter(|p| p.is_file()).filter(|p| {
        std::fs::read(p).map(|bytes| !bytes.starts_with(b"#!/bin/sh\n# Dray Cloud's gh")).unwrap_or(false)
    });
    match found.next() {
        Some(gh) => Some(gh),
        None => crate::binpath::gh().await.filter(|p| p.is_absolute()),
    }
}

async fn binary(agent: Agent) -> Option<PathBuf> {
    let bin = match agent.harness() {
        Some(Harness::ClaudeCode) => crate::binpath::claude().await,
        Some(harness) => crate::binpath::agent_binary(harness).await,
        None => real_gh().await?,
    };
    bin.is_absolute().then_some(bin)
}

/// Why a login ended, read off its own words, which name it in English on
/// every Windows: Go's own, or the name of the call that failed.
fn why(text: &str) -> ErrorKind {
    let text = text.to_lowercase();
    let says = |needles: &[&str]| needles.iter().any(|n| text.contains(n));
    if says(&["expired_token", "has expired", "authentication timed out"])
        || (says(&["context deadline exceeded"]) && !says(&["client.timeout"]))
    {
        ErrorKind::CodeExpired
    } else if says(&["access_denied"]) {
        ErrorKind::Denied
    } else if says(&["slow_down"]) {
        ErrorKind::ClockSkew
    } else if says(&["unknown flag"]) {
        ErrorKind::Unsupported
    } else if says(&["error connecting to", "no such host", "connectex", "connection refused", "is unreachable", "proxyconnect", "no route to host"]) {
        ErrorKind::Offline
    } else if says(&["x509", "tls: "]) {
        ErrorKind::Tls
    } else if says(&["wsarecv", "wsasend", "forcibly closed", "connection was aborted", "broken pipe", "eof", "http2: "]) {
        ErrorKind::ConnectionLost
    } else if says(&["http 4", "http 5"]) {
        ErrorKind::Refused
    } else {
        ErrorKind::from_words(&text)
    }
}

/// Whether a login that ended this way is worth a fresh code, with nothing for
/// the reader to change first. gh gives up on the first request that fails, so
/// one dropped connection in minutes of waiting ends it.
fn worth_another(kind: ErrorKind) -> bool {
    kind.is_network() || matches!(kind, ErrorKind::CodeExpired | ErrorKind::Refused)
}

/// Keeps where gh's sign-in stands, for the report of it failing or being
/// closed: only this side knows what gh said.
fn note(agent: Agent, step: InstallStep, kind: ErrorKind) {
    if agent == Agent::Gh {
        install_error::note(OnboardingStep::GithubSignIn, None, step, kind);
    }
}

/// Starts `agent`'s own login here and answers its link, with the code to
/// type there for a device flow.
pub async fn start(agent: String) -> Result<LoginStart, String> {
    let agent = Agent::parse(&agent).map_err(|e| e.to_string())?;
    start_within(agent, FIRST_TRIES).await
}

/// A fresh link and code for a device flow whose [`wait`] just failed, or
/// `None` where another would end the same way. The reader never pressed
/// anything wrong, so they are not asked to start over.
pub async fn again(agent: String) -> Result<Option<LoginStart>, String> {
    let agent = Agent::parse(&agent).map_err(|e| e.to_string())?;
    if !ENDED.lock().unwrap().take().is_some_and(|(ended, kind)| ended == agent && worth_another(kind)) {
        return Ok(None);
    }
    start_within(agent, AGAIN_TRIES).await.map(Some)
}

/// How the last device flow ended without a sign-in, until [`again`] reads it.
static ENDED: Mutex<Option<(Agent, ErrorKind)>> = Mutex::new(None);

async fn start_within(agent: Agent, pauses: &'static [u64]) -> Result<LoginStart, String> {
    let since = cancels();
    ENDED.lock().unwrap().take();
    note(agent, InstallStep::RequestCode, ErrorKind::Cancelled);
    let Some(bin) = binary(agent).await else {
        note(agent, InstallStep::RequestCode, ErrorKind::MissingCommand);
        return Err(format!("{} isn't installed here.", agent.label()));
    };
    let started = tokio::task::spawn_blocking(move || {
        let mut pauses = pauses.iter();
        loop {
            match start_blocking(agent, &bin, since) {
                Err(err) if err.downcast_ref::<NoCode>().is_some_and(|no| no.0.is_network()) => {
                    let Some(pause) = pauses.next() else { return Err(err) };
                    let until = Instant::now() + Duration::from_secs(*pause);
                    while Instant::now() < until {
                        if cancels() != since {
                            bail!(CANCELLED);
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                done => return done,
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    match &started {
        Ok(_) => note(agent, InstallStep::WaitForCode, ErrorKind::Cancelled),
        Err(err) => {
            let kind = match err.downcast_ref::<NoCode>() {
                Some(no) => no.0,
                None if err.to_string() == CANCELLED => ErrorKind::Cancelled,
                None => err.chain().find_map(|c| c.downcast_ref::<std::io::Error>()).map_or(ErrorKind::NotStarted, ErrorKind::from_io),
            };
            note(agent, InstallStep::RequestCode, kind);
        }
    }
    started.map_err(|e| format!("{e:#}"))
}

/// A login that ended before it drew its link.
#[derive(Debug)]
struct NoCode(ErrorKind, String);

impl std::fmt::Display for NoCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

impl std::error::Error for NoCode {}

fn start_blocking(agent: Agent, bin: &std::path::Path, since: u64) -> Result<LoginStart> {
    end(take());
    // Wide, so the link is never wrapped across lines.
    let pair = native_pty_system()
        .openpty(PtySize { rows: 40, cols: 1000, pixel_width: 0, pixel_height: 0 })
        .context("couldn't open a terminal for the sign-in")?;
    let mut cmd = CommandBuilder::new(bin);
    cmd.args(agent.args());
    cmd.env("PATH", crate::harness::agent_path(bin));
    // The reader opens the link from Dray, on whichever machine they sit at;
    // this one may have no browser at all.
    cmd.env("BROWSER", "true");
    cmd.env("GH_BROWSER", "true");
    // gh then skips its questions (git setup among them) and only polls.
    cmd.env("GH_PROMPT_DISABLED", "1");
    for token in ["GH_TOKEN", "GITHUB_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY"] {
        cmd.env_remove(token);
    }
    if let Some(home) = std::env::home_dir() {
        cmd.cwd(home);
    }
    let child = pair.slave.spawn_command(cmd).with_context(|| format!("couldn't start {}'s sign-in", agent.label()))?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader()?;
    let writer = pair.master.take_writer()?;
    let out = Arc::new(Mutex::new(String::new()));
    let sink = out.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            sink.lock().unwrap().push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    });
    let mut run = Run { child, started: std::time::SystemTime::now(), writer, out, _master: pair.master };

    let deadline = Instant::now() + URL_WAIT;
    let mut picked = false;
    let mut answered = 0;
    loop {
        let raw = run.out.lock().unwrap().clone();
        // Where the cursor is, as a terminal would say. Windows' ConPTY opens
        // by asking and holds the child's output until it hears back, so gh
        // there drew nothing at all.
        for _ in answered..raw.matches(CURSOR_ASK).count() {
            run.writer.write_all(b"\x1b[1;1R")?;
            run.writer.flush()?;
            answered += 1;
        }
        if agent == Agent::Gh && !picked && plain(&raw).contains(GH_ENTER) {
            run.writer.write_all(b"\r")?;
            run.writer.flush()?;
            picked = true;
        }
        // agy opens on a menu of sign-in methods, Google's first.
        if agent == Agent::Antigravity && !picked && plain(&raw).contains("Select login method") {
            run.writer.write_all(b"\r")?;
            run.writer.flush()?;
            picked = true;
        }
        if let Some(start) = ready(agent, &raw) {
            return put_unless_cancelled(agent, run, since).map(|()| start);
        }
        if cancels() != since {
            end(Some((agent, run)));
            bail!(CANCELLED);
        }
        let exited = run.child.try_wait().ok().flatten().is_some();
        if exited || Instant::now() > deadline {
            // Its last words can land after it is gone.
            if exited {
                std::thread::sleep(Duration::from_millis(200));
            }
            let text = plain(&run.out.lock().unwrap());
            end(Some((agent, run)));
            let kind = match why(&text) {
                ErrorKind::Unknown if !exited => ErrorKind::Stalled,
                kind => kind,
            };
            return Err(NoCode(kind, format!("{} gave no sign-in link: {}", agent.label(), last_words(&text, None, agent))).into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Types the reader's code into Claude's login and waits for it to finish.
pub async fn finish(code: String) -> Result<(), String> {
    let code = code.trim().to_string();
    if code.is_empty() || code.len() > 2000 || code.chars().any(char::is_control) {
        return Err("That isn't a sign-in code.".into());
    }
    let since = cancels();
    tokio::task::spawn_blocking(move || finish_blocking(&code, since)).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))
}

fn finish_blocking(code: &str, since: u64) -> Result<()> {
    let (agent, mut run) = take().ok_or_else(|| anyhow!(ENDED_EARLY))?;
    if !agent.takes_code() {
        put(agent, run);
        bail!("{} takes no code here.", agent.label());
    }
    let before = run.out.lock().unwrap().len();
    // Typed, then Enter on its own: Ink reads a pasted run with a newline
    // inside as text.
    run.writer.write_all(code.as_bytes())?;
    run.writer.flush()?;
    std::thread::sleep(Duration::from_millis(300));
    run.writer.write_all(b"\r")?;
    run.writer.flush()?;

    let deadline = Instant::now() + CODE_WAIT;
    loop {
        if cancels() != since {
            end(Some((agent, run)));
            bail!(CANCELLED);
        }
        let text = plain(&run.out.lock().unwrap()[before..]);
        if let Some(words) = refusal(&text) {
            end(Some((agent, run)));
            bail!("{words}");
        }
        if agent == Agent::Antigravity && agy_signed_in_since(run.started) {
            end(Some((agent, run)));
            return Ok(());
        }
        if let Some(status) = run.child.try_wait().ok().flatten() {
            if status.success() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
            let text = plain(&run.out.lock().unwrap()[before..]);
            bail!("{}", last_words(&text, Some(code), agent));
        }
        if Instant::now() > deadline {
            let text = plain(&run.out.lock().unwrap()[before..]);
            end(Some((agent, run)));
            bail!("{}", last_words(&text, Some(code), agent));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits up to [`POLL`] for a device flow to finish, once the reader has
/// typed the code on the agent's page: true once signed in, false while it
/// still waits.
pub async fn wait() -> Result<bool, String> {
    tokio::task::spawn_blocking(wait_blocking).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))
}

fn wait_blocking() -> Result<bool> {
    let deadline = Instant::now() + POLL;
    let since = cancels();
    loop {
        let Some((agent, mut run)) = take() else {
            bail!(ENDED_EARLY);
        };
        if let Some(status) = run.child.try_wait().ok().flatten() {
            if status.success() {
                signed_in(agent);
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(200));
            let text = plain(&run.out.lock().unwrap());
            let kind = why(&text);
            note(agent, InstallStep::WaitForCode, kind);
            *ENDED.lock().unwrap() = Some((agent, kind));
            bail!("{}", last_words(&text, None, agent));
        }
        put_unless_cancelled(agent, run, since)?;
        if Instant::now() > deadline {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Drops what this server remembers about who `agent` was. `gh`'s account is
/// cached, "nobody" included, so without this the read right after a sign-in
/// still answers the "not signed in" taken before it. Claude's and Codex's are
/// read fresh every time.
fn signed_in(agent: Agent) {
    if agent == Agent::Gh {
        install_error::clear(OnboardingStep::GithubSignIn, None);
        crate::issues::github::forget_account();
    }
    #[cfg(target_os = "linux")]
    if agent == Agent::Omp {
        tokio::runtime::Handle::current().spawn(async {
            if let Ok(home) = crate::store::get_home_app_dir().await {
                crate::cloud_machine::keep_keyring(&home).await;
            }
        });
    }
}

/// Ends a sign-in the reader walked away from.
pub async fn cancel() {
    CANCELS.fetch_add(1, Ordering::SeqCst);
    let _ = tokio::task::spawn_blocking(|| end(take())).await;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// One login at a time here too: a test's start or cancel ends another's.
    #[cfg(unix)]
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Closing the sign-in while it starts, or while its code is checked, ends
    /// the login: both hold it out of [`RUN`], where a cancel found nothing
    /// and left it running.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_cancel_ends_a_login_that_is_starting_or_checking_a_code() {
        let _one = ONE.lock().await;
        let dir = std::env::temp_dir().join(format!("dray-login-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let login = |name: &str, body: &str| {
            let path = dir.join(name);
            crate::test_script::script(&path, &format!("#!/bin/sh\necho $$ > {}/{name}.pid\n{body}", dir.display()));
            path
        };
        let link = "echo https://claude.com/cai/oauth/authorize?code=true\n";
        let gone = |name: &str| {
            let pid = std::fs::read_to_string(dir.join(format!("{name}.pid"))).unwrap();
            !std::process::Command::new("kill").args(["-0", pid.trim()]).stderr(std::process::Stdio::null()).status().unwrap().success()
        };
        let cancelled = async |job: tokio::task::JoinHandle<Result<()>>| {
            tokio::time::sleep(Duration::from_secs(1)).await;
            cancel().await;
            let ended = tokio::time::timeout(Duration::from_secs(5), job).await.expect("still running").unwrap();
            assert_eq!(ended.unwrap_err().to_string(), CANCELLED);
        };

        let checking = login("checking", &format!("{link}read code\nsleep 60\n"));
        start_blocking(Agent::Claude, &checking, cancels()).unwrap();
        let since = cancels();
        cancelled(tokio::task::spawn_blocking(move || finish_blocking("a-code", since))).await;
        assert!(gone("checking"));

        let starting = login("starting", "sleep 60\n");
        let since = cancels();
        cancelled(tokio::task::spawn_blocking(move || start_blocking(Agent::Claude, &starting, since).map(drop))).await;
        assert!(gone("starting"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Runs the real `claude auth login` in an empty home: a link comes back,
    /// and a made-up code is refused rather than waited on.
    #[test]
    #[ignore = "runs claude auth login"]
    fn a_made_up_code_is_refused_by_claude() {
        let bin = PathBuf::from(std::env::var("CLAUDE_BIN").unwrap());
        let start = start_blocking(Agent::Claude, &bin, cancels()).unwrap();
        assert!(start.url.contains("oauth/authorize"), "{}", start.url);
        let t = Instant::now();
        let err = finish_blocking("not-a-real-code#state", cancels()).unwrap_err().to_string();
        eprintln!("refused in {:?}: {err}", t.elapsed());
    }

    /// gh's default scopes leave out `workflow`, and without it GitHub
    /// refuses an agent's push to CI files.
    #[test]
    fn the_gh_sign_in_asks_for_workflow() {
        assert!(Agent::Gh.args().windows(2).any(|w| w == ["--scopes", "workflow"]));
        assert!(Agent::Gh.args().contains(&"--web"));
    }

    /// The Cloud page reads who gh is before the reader signs in, which holds
    /// "nobody"; the read after a finished sign-in must not get that back.
    #[test]
    fn a_gh_sign_in_drops_the_held_nobody() {
        crate::issues::github::hold_no_account();
        signed_in(Agent::Codex);
        assert!(crate::issues::github::account_held(), "only gh's sign-in touches gh's answer");
        signed_in(Agent::Gh);
        assert!(!crate::issues::github::account_held());
    }

    /// The whole device flow against github.com, as the Cloud page drives it:
    /// read (nobody), sign in, read again. Prints the code to stderr; someone
    /// enters it at github.com/login/device within 14 minutes. Run with
    /// `GH_CONFIG_DIR` set to an empty folder so no real login is touched.
    /// How long the real gh takes to draw its device link and code in the
    /// PTY, then let go. Run with `GH_CONFIG_DIR` set to an empty folder.
    #[test]
    #[ignore = "runs gh auth login --web against github.com"]
    fn live_gh_draws_its_device_link() {
        assert!(std::env::var_os("GH_CONFIG_DIR").is_some(), "set GH_CONFIG_DIR to an empty folder");
        let rt = tokio::runtime::Runtime::new().unwrap();
        let gh = rt.block_on(real_gh()).expect("gh");
        let started = Instant::now();
        let start = start_blocking(Agent::Gh, &gh, cancels());
        eprintln!("gh answered after {:?}: {}", started.elapsed(), start.as_ref().map_or_else(|e| format!("{e:#}"), |s| s.url.clone()));
        end(take());
        assert!(start.unwrap().code.is_some());
    }

    #[test]
    #[ignore = "runs gh auth login --web and waits for a person"]
    fn a_real_gh_device_flow_reads_back_signed_in() {
        assert!(std::env::var_os("GH_CONFIG_DIR").is_some(), "set GH_CONFIG_DIR to an empty folder");
        let rt = tokio::runtime::Runtime::new().unwrap();
        assert!(rt.block_on(crate::issues::github::account()).is_err(), "start signed out");
        let gh = rt.block_on(real_gh()).expect("gh");
        let start = start_blocking(Agent::Gh, &gh, cancels()).unwrap();
        eprintln!("enter {} at {}", start.code.unwrap(), start.url);
        let deadline = Instant::now() + Duration::from_secs(14 * 60);
        while !wait_blocking().unwrap() {
            assert!(Instant::now() < deadline, "nobody entered the code");
        }
        let account = rt.block_on(crate::issues::github::account()).expect("signed in after the flow");
        eprintln!("signed in as {}", account.user_id);
    }

    #[test]
    fn reads_claudes_link_off_an_osc8_hyperlink() {
        let raw = "Browser didn't open? Use the URL below to sign in (c to copy)\r\n\r\n\x1b]8;id=lu60lx;https://claude.ai/oauth/authorize?code=true&client_id=abc&state=xyz\x07https://claude.ai/oauth/authorize?code=true&client_id=abc&state=xyz\x1b]8;;\x07\r\n";
        let start = ready(Agent::Claude, raw).unwrap();
        assert_eq!(start.url, "https://claude.ai/oauth/authorize?code=true&client_id=abc&state=xyz");
        assert_eq!(start.code, None);
        assert!(ready(Agent::Claude, "Opening browser to sign in…").is_none());
    }

    /// As codex 0.174.0 drew `login --device-auth`.
    #[test]
    fn reads_codexs_device_link_and_code() {
        let raw = "Follow these steps to sign in with ChatGPT using device code authorization:\r\n\r\n1. Open this link in your browser and sign in to your account\r\n   \x1b[94mhttps://auth.openai.com/codex/device\x1b[0m\r\n\r\n2. Enter this one-time code \x1b[90m(expires in 15 minutes)\x1b[0m\r\n   \x1b[94mABCD-EFGH1\x1b[0m\r\n";
        let start = ready(Agent::Codex, raw).unwrap();
        assert_eq!(start.url, "https://auth.openai.com/codex/device");
        assert_eq!(start.code.as_deref(), Some("ABCD-EFGH1"));
        assert!(ready(Agent::Codex, "1. Open this link in your browser\r\n   https://auth.openai.com/codex/device\r\n").is_none(), "no code yet");
    }

    /// As gh 2.97.0 drew `auth login --web` with prompts off.
    #[test]
    fn reads_ghs_device_link_and_code() {
        let raw = "\r\n! First copy your one-time code: 1A2B-3C4D\r\nOpen this URL to continue in your web browser: https://github.com/login/device\r\n";
        let start = ready(Agent::Gh, raw).unwrap();
        assert_eq!(start.url, "https://github.com/login/device");
        assert_eq!(start.code.as_deref(), Some("1A2B-3C4D"));
    }

    /// As gh 2.107.0 draws it, the code in brackets, the clipboard named.
    #[test]
    fn reads_ghs_bracketed_device_code() {
        let raw = "\x1b[0;33m!\x1b[0m One-time code (\x1b[0;1;39m9497-68A4\x1b[0m) copied to clipboard\r\n\x1b[0;1;39mOpen this URL\x1b[0m to continue in your web browser: https://github.com/login/device\r\n";
        let start = ready(Agent::Gh, raw).unwrap();
        assert_eq!(start.url, "https://github.com/login/device");
        assert_eq!(start.code.as_deref(), Some("9497-68A4"));
    }

    /// Each other agent's page, by the host Boat's `login.sh` reads it from:
    /// a docs link printed beside it is never taken for the sign-in.
    #[test]
    fn each_agent_takes_only_its_own_sign_in_link() {
        let grok = "See https://docs.x.ai/cli first.\r\nOpen https://accounts.x.ai/device?user_code=ABCD-EFGH and enter ABCD-EFGH\r\n";
        let start = ready(Agent::Grok, grok).unwrap();
        assert_eq!(start.url, "https://accounts.x.ai/device?user_code=ABCD-EFGH");
        assert_eq!(start.code.as_deref(), Some("ABCD-EFGH"));

        let fx = "Visit https://vercel.com/oauth/device?user_code=WXYZ-1234\r\nCode: WXYZ-1234\r\n";
        assert_eq!(ready(Agent::Fx, fx).unwrap().url, "https://vercel.com/oauth/device?user_code=WXYZ-1234");

        let opencode = "Go to \x1b[1mhttps://auth.openai.com/codex/device\x1b[0m and enter \x1b[1mQOER-R0LYJ\x1b[0m\r\n";
        let start = ready(Agent::OpenCode, opencode).unwrap();
        assert_eq!((start.url.as_str(), start.code.as_deref()), ("https://auth.openai.com/codex/device", Some("QOER-R0LYJ")));
        assert!(ready(Agent::Pi, "Read https://pi.dev/docs while you wait\r\n").is_none());

        let agy = "Open this link to sign in:\r\nhttps://accounts.google.com/o/oauth2/auth?client_id=x&state=y\r\nPaste the code:";
        let start = ready(Agent::Antigravity, agy).unwrap();
        assert_eq!((start.url.as_str(), start.code), ("https://accounts.google.com/o/oauth2/auth?client_id=x&state=y", None));
    }

    #[test]
    fn a_device_code_is_never_a_date_or_a_flag() {
        assert_eq!(find_device_code("on 2026-12-06 with --device-auth"), None);
        assert_eq!(find_device_code("code: WXYZ-1234"), Some("WXYZ-1234".into()));
    }

    /// As setup-token v2.1.332 drew a refused code, at 80 columns; auth login
    /// shares its code prompt.
    #[test]
    fn a_refused_code_reads_as_its_error() {
        let raw = "\x1b[1C\x1b[1A\u{2718}\x1b[4GOAuth error: That code\x1b[27Gwasn't\x1b[34Gaccepted.\x1b[44GIt\x1b[47Gmay\x1b[51Gbe\x1b[54Gincomplete,\x1b[66Gexpired,\r\r\n\x1b[4Galready\x1b[12Gused.\r\r\n\r\r\n\x1b[2GPress\x1b[8GEnter\x1b[14Gto\x1b[17Gretry\r\r\n";
        assert_eq!(
            refusal(&plain(raw)).as_deref(),
            Some("OAuth error: That code wasn't accepted. It may be incomplete, expired, already used.")
        );
        assert_eq!(refusal("Finishing sign-in…"), None);
    }

    #[test]
    fn a_refusal_names_the_newest_line_never_the_code() {
        let text = "Paste code here if prompted\nabc#def\nOAuth error: Invalid code\n  \n";
        assert_eq!(last_words(text, Some("abc#def"), Agent::Claude), "OAuth error: Invalid code");
        let tip = "! Did you know that expiring tokens can be requested with --expiring?\r\n\r\n";
        assert_eq!(last_words(tip, None, Agent::Gh), "GitHub didn't answer.");
        let old = "unknown flag: --git-protocol\n\nUsage:  gh auth login [flags]\n\n      --with-token        Read token from standard input\n";
        assert_eq!(last_words(old, None, Agent::Gh), "unknown flag: --git-protocol");
    }

    /// As gh 2.14.0 drew it: no link, and nothing until Enter.
    #[test]
    fn an_older_gh_waiting_on_enter_is_ready() {
        let raw = "\x1b[0;33m!\x1b[0m First copy your one-time code: \x1b[0;1;39mF8E9-F9B5\x1b[0m\r\n\x1b[0;1;39mPress Enter\x1b[0m to open github.com in your browser... ";
        let start = ready(Agent::Gh, raw).unwrap();
        assert_eq!((start.url.as_str(), start.code.as_deref()), (GH_DEVICE, Some("F8E9-F9B5")));
    }

    /// Each as gh said it, on Linux and on Windows.
    #[test]
    fn a_login_is_named_by_how_it_ended() {
        let post = |said: &str| why(&format!("failed to authenticate via web browser: Post \"https://github.com/login/oauth/access_token\": {said}"));
        assert_eq!(post("proxyconnect tcp: dial tcp 127.0.0.1:9: connect: connection refused"), ErrorKind::Offline);
        assert_eq!(post("dial tcp 140.82.121.4:443: connectex: No connection could be made because the target machine actively refused it."), ErrorKind::Offline);
        assert_eq!(post("read tcp 127.0.0.1:1->127.0.0.1:2: read: connection reset by peer"), ErrorKind::ConnectionLost);
        assert_eq!(post("read tcp 10.0.0.2:1->140.82.121.4:443: wsarecv: An existing connection was forcibly closed by the remote host."), ErrorKind::ConnectionLost);
        assert_eq!(post("EOF"), ErrorKind::ConnectionLost);
        assert_eq!(post("tls: failed to verify certificate: x509: certificate signed by unknown authority"), ErrorKind::Tls);
        assert_eq!(why("error connecting to github.com\ncheck your internet connection or https://githubstatus.com"), ErrorKind::Offline);
        assert_eq!(why("failed to authenticate via web browser: context deadline exceeded"), ErrorKind::CodeExpired);
        assert_eq!(why("failed to authenticate via web browser: The authorization request was denied. (access_denied)"), ErrorKind::Denied);
        assert_eq!(why("failed to authenticate via web browser: too many slow_down responses; detected clock drift of roughly 40%"), ErrorKind::ClockSkew);
        assert_eq!(why("failed to authenticate via web browser: HTTP 503"), ErrorKind::Refused);
        assert!([ErrorKind::ConnectionLost, ErrorKind::CodeExpired, ErrorKind::Refused].into_iter().all(worth_another));
        assert!(![ErrorKind::Denied, ErrorKind::ClockSkew, ErrorKind::Unknown].into_iter().any(worth_another));
    }

    /// Stands in for gh: draws a code, then ends as told. A dropped wait gets
    /// a fresh code; one the reader turned down does not.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_dropped_wait_gets_a_fresh_code_and_a_refused_one_does_not() {
        let _one = ONE.lock().await;
        let dir = std::env::temp_dir().join(format!("dray-gh-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let ends = |name: &str, said: &str| {
            let path = dir.join(name);
            let code = "First copy your one-time code: 1A2B-3C4D\nOpen this URL to continue in your web browser: https://github.com/login/device";
            crate::test_script::script(&path, &format!("#!/bin/sh\necho '{code}'\nsleep 1\necho '{said}'\nexit 1\n"));
            path
        };
        for (said, again) in [("Post x: read: connection reset by peer", true), ("denied (access_denied)", false)] {
            let gh = ends(if again { "drops" } else { "denied" }, said);
            tokio::task::spawn_blocking(move || {
                start_blocking(Agent::Gh, &gh, cancels()).unwrap();
                assert!(wait_blocking().unwrap_err().to_string().contains(if again { "reset" } else { "access_denied" }));
            })
            .await
            .unwrap();
            let (agent, kind) = ENDED.lock().unwrap().take().unwrap();
            assert_eq!((agent, worth_another(kind)), (Agent::Gh, again));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // PROBE: thrown away before review.
    fn masked(raw: &str) -> String {
        let mut out = raw.to_string();
        while let Some(code) = find_device_code(&plain(&out)).filter(|c| c != "XXXX-XXXX") {
            out = out.replace(&code, "xxxx-xxxx");
        }
        format!("{out:?}")
    }

    /// A CONNECT proxy: waits `delay` on each connect, and from `cut` seconds
    /// in, for `out` seconds, either refuses and closes everything or goes silent.
    fn probe_proxy(delay: u64, cut: u64, out: u64, silent: bool) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let t0 = Instant::now();
        let down = move || cut > 0 && (cut..cut + out).contains(&t0.elapsed().as_secs());
        std::thread::spawn(move || {
            for a in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut a = a;
                    if down() && !silent {
                        return;
                    }
                    let mut head = Vec::new();
                    let mut b = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        if a.read(&mut b).unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(b[0]);
                    }
                    let head = String::from_utf8_lossy(&head).to_string();
                    eprintln!("  proxy {:?} {}", t0.elapsed(), head.lines().next().unwrap_or(""));
                    std::thread::sleep(Duration::from_secs(delay));
                    let Ok(mut c) = std::net::TcpStream::connect(head.split(' ').nth(1).unwrap()) else { return };
                    let _ = a.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
                    let pump = move |mut from: std::net::TcpStream, mut to: std::net::TcpStream| {
                        from.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
                        let mut buf = [0u8; 16384];
                        loop {
                            if down() {
                                if !silent {
                                    let _ = to.shutdown(std::net::Shutdown::Both);
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(200));
                                continue;
                            }
                            match from.read(&mut buf) {
                                Ok(0) => {
                                    let _ = to.shutdown(std::net::Shutdown::Both);
                                    return;
                                }
                                Ok(n) => {
                                    if to.write_all(&buf[..n]).is_err() {
                                        return;
                                    }
                                }
                                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                                Err(_) => return,
                            }
                        }
                    };
                    let (a2, c2) = (a.try_clone().unwrap(), c.try_clone().unwrap());
                    std::thread::spawn(move || pump(a2, c2));
                    c.flush().unwrap();
                    pump(c, a);
                });
            }
        });
        port
    }

    #[test]
    #[ignore = "probe"]
    fn probe_one() {
        let name = std::env::var("PROBE").unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        if name == "old" {
            let dir = std::env::temp_dir().join("dray-old-gh");
            let _ = std::fs::create_dir_all(&dir);
            let (os, bin) = if cfg!(windows) { ("windows_amd64.zip", "bin/gh.exe") } else { ("linux_amd64.tar.gz", "gh_2.14.0_linux_amd64/bin/gh") };
            let url = format!("https://github.com/cli/cli/releases/download/v2.14.0/gh_2.14.0_{os}");
            std::process::Command::new("curl").args(["-sSL", "-o", "gh.pkg", &url]).current_dir(&dir).status().unwrap();
            // Windows' own tar reads a zip; Git's, first on PATH, does not.
            let tar = if cfg!(windows) { "C:/Windows/System32/tar.exe" } else { "tar" };
            std::process::Command::new(tar).args(["-xf", "gh.pkg"]).current_dir(&dir).status().unwrap();
            let bin = dir.join(bin);
            let path = std::env::var_os("PATH").unwrap();
            let dirs = [bin.parent().unwrap().to_path_buf()].into_iter().chain(std::env::split_paths(&path));
            unsafe { std::env::set_var("PATH", std::env::join_paths(dirs).unwrap()) };
        }
        let gh = rt.block_on(real_gh()).expect("gh");
        eprintln!("[{name}] {}", String::from_utf8_lossy(&std::process::Command::new(&gh).arg("--version").output().unwrap().stdout).lines().next().unwrap_or(""));
        let (proxy, waits): (Option<u16>, u64) = match name.as_str() {
            "plain" | "nogit" => (None, 60),
            "lapse" => (None, 16 * 60),
            "again" => (None, 0),
            "refused" => (Some(9), 0),
            "slow20" => (Some(probe_proxy(20, 0, 0, false)), 10),
            "slow40" => (Some(probe_proxy(40, 0, 0, false)), 0),
            "drop-idle" => (Some(probe_proxy(0, 15, 1, false)), 60),
            "drop25" => (Some(probe_proxy(0, 15, 25, false)), 75),
            "old" => (None, 10),
            "drop8" => (Some(probe_proxy(0, 15, 8, false)), 60),
            "silent40" => (Some(probe_proxy(0, 15, 40, true)), 90),
            other => panic!("{other}"),
        };
        if let Some(port) = proxy {
            unsafe { std::env::set_var("HTTPS_PROXY", format!("http://127.0.0.1:{port}")) };
        }
        let dir = std::env::temp_dir().join(format!("dray-probe-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        unsafe { std::env::set_var("GH_CONFIG_DIR", &dir) };
        let t = Instant::now();
        for round in 0..if name == "again" { 4 } else { 1 } {
            let t = Instant::now();
            let started = rt.block_on(start("gh".into()));
            eprintln!("[{name}] start {round} {:?}: {}; noted {:?}", t.elapsed(), match &started { Ok(s) => format!("ok {} code {}", s.url, s.code.is_some()), Err(e) => format!("ERR {e}") }, install_error::latest(OnboardingStep::GithubSignIn, None));
            if name == "again" {
                rt.block_on(cancel());
                eprintln!("[{name}] cancelled after {:?}", t.elapsed());
            }
            if started.is_err() {
                return;
            }
        }
        while t.elapsed() < Duration::from_secs(waits) {
            if let Err(e) = rt.block_on(wait()) {
                eprintln!("[{name}] {:?} wait ended: {e}; noted {:?}", t.elapsed(), install_error::latest(OnboardingStep::GithubSignIn, None));
                match rt.block_on(again("gh".into())) {
                    Ok(Some(s)) => eprintln!("[{name}] {:?} fresh code {}", t.elapsed(), s.code.is_some()),
                    other => {
                        eprintln!("[{name}] {:?} no fresh code: {:?}", t.elapsed(), other.map(|_| ()));
                        return;
                    }
                }
            }
        }
        eprintln!("[{name}] still waiting after {:?}", t.elapsed());
        end(take());
    }

    pub(crate) fn probe_all() {
        let names = ["plain", "again", "refused", "slow40", "drop8", "drop25", "silent40", "old"];
        let runs: Vec<_> = names
            .into_iter()
            .map(|name| {
                std::thread::spawn(move || {
                    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
                    command.args(["agent_login::tests::probe_one", "--exact", "--ignored", "--nocapture"]).env("PROBE", name).stdin(std::process::Stdio::null());
                    if name == "nogit" {
                        let path = std::env::var_os("PATH").unwrap();
                        let kept = std::env::split_paths(&path).filter(|d| !d.join(if cfg!(windows) { "git.exe" } else { "git" }).is_file());
                        command.env("PATH", std::env::join_paths(kept).unwrap());
                    }
                    #[cfg(windows)]
                    std::os::windows::process::CommandExt::creation_flags(&mut command, crate::platform::CREATE_NO_WINDOW);
                    let out = command.output().unwrap();
                    println!("===== {name} {}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
                })
            })
            .collect();
        for run in runs {
            let _ = run.join();
        }
    }

    #[test]
    #[ignore = "probe"]
    fn probe_everything() {
        probe_all();
    }
}
