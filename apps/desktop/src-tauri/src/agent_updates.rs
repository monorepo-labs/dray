//! Whether an agent CLI has a newer version out, and running its own updater.
//!
//! **"Latest" is asked of each vendor's own source, never inferred.** Only grok
//! can answer from its CLI (`grok update --check --json`); the other four are
//! the URLs their own updaters read, measured against each installed CLI:
//! Claude Code's release channel file, pi's `latest-version` endpoint, fx's
//! `latest.txt` from its `setup.sh`, and npm for Codex, whose standalone
//! installer publishes the same version numbers.
//!
//! **The update is the CLI's own command, run with stdin closed.** All five
//! finish without a prompt (measured), and each knows how it was installed —
//! pi picks npm, pnpm or bun itself — which no table here could.

use crate::agent_keep::{self, Kept};
use crate::analytics::OnboardingStep;
use crate::binpath;
use crate::harness::{agent_path, Harness};
use crate::install_error::{remember, ErrorKind, InstallError, InstallStep};
use crate::process_tree::{Tree, CLEAN_UP};
use serde::Serialize;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::process::Command;
use ts_rs::TS;

const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// An updater downloads a whole binary or package, so it gets far longer than a
/// probe — but still a bound, or a CLI that decided to prompt would hold the
/// button spinning until the app restarted.
const UPDATE_TIMEOUT: Duration = Duration::from_secs(300);
/// An install is cut off when its process tree has read and written nothing
/// for this long, not at a fixed time: each agent downloads 136–315 MB on
/// Windows, and a fixed 300s needed 8 Mbit/s for Claude Code alone, which
/// onboarding's readers on slower lines did not have (#2185).
const INSTALL_STALL: Duration = Duration::from_secs(300);
/// The outer bound, for a tree that keeps moving and never finishes, or an OS
/// that counts no bytes for us (a Mac).
const INSTALL_CAP: Duration = Duration::from_secs(45 * 60);
const WATCH_EVERY: Duration = Duration::from_secs(5);

/// The vendor's installer, run with no window: `/bin/sh` off Windows, and on it
/// the PowerShell `install.ps1` each vendor publishes for it, which Windows'
/// own PowerShell 5.1 runs.
#[cfg(not(windows))]
fn installer(script: &str) -> Command {
    let script = without_curl(script, has_tool("curl"), has_tool("wget"));
    let mut command = Command::new("/bin/sh");
    command.args(["-c", &fetched_first(&script)]).stdin(Stdio::null());
    command
}

/// Opens the line [`fetched_first`] adds for a fetch that failed.
#[cfg_attr(windows, allow(dead_code))]
const FETCH_FAILED: &str = "dray-fetch-failed ";

/// `fetch | shell` with the fetch done before the shell starts. Piped, a failed
/// fetch hands the shell an empty script, which ends as a success.
#[cfg_attr(windows, allow(dead_code))]
fn fetched_first(script: &str) -> String {
    match script.rsplit_once(" | ") {
        Some((fetch, shell)) => {
            let tool = fetch.split(' ').next().unwrap_or_default();
            format!(
                "script=$({fetch}) || {{ echo \"{FETCH_FAILED}{tool} $?\" >&2; exit 1; }}\nprintf '%s\\n' \"$script\" | {shell}"
            )
        }
        None => script.to_string(),
    }
}

/// The kind of a failed fetch, off curl's or wget's own exit code.
#[cfg_attr(windows, allow(dead_code))]
fn fetch_failure(printed: &str) -> Option<ErrorKind> {
    let (tool, code) = printed.lines().rev().find_map(|line| line.strip_prefix(FETCH_FAILED))?.split_once(' ')?;
    Some(match (tool, code.trim().parse::<i32>().ok()?) {
        ("curl", 5..=7) | ("wget", 4) => ErrorKind::Offline,
        ("curl", 22) | ("wget", 8) => ErrorKind::Refused,
        ("curl", 28) => ErrorKind::TimedOut,
        ("curl", 35 | 51 | 53 | 58 | 60 | 77 | 80 | 83) | ("wget", 5) => ErrorKind::Tls,
        ("curl", 16 | 18 | 52 | 55 | 56 | 92) => ErrorKind::ConnectionLost,
        _ => ErrorKind::Unknown,
    })
}

#[cfg(not(windows))]
fn has_tool(name: &str) -> bool {
    ["/usr/bin", "/bin", "/usr/local/bin"].iter().any(|dir| std::path::Path::new(dir).join(name).is_file())
}

/// Whether curl has to be installed before this agent's installer can run:
/// pi's, omp's and OpenCode's fetch with curl inside, and the rest fall back to wget,
/// so they need it only where wget is missing too.
#[cfg(target_os = "linux")]
fn needs_curl(harness: Harness) -> bool {
    !has_tool("curl") && (matches!(harness, Harness::Pi | Harness::Omp | Harness::OpenCode) || !has_tool("wget"))
}

/// `script` fetched with wget where there is no curl: fresh Ubuntu desktops
/// ship wget alone. Claude's, Codex's, Grok's, Antigravity's and fx's
/// installers fall back to wget inside too; pi's and OpenCode's get curl
/// installed first ([`needs_curl`]).
#[cfg_attr(windows, allow(dead_code))]
fn without_curl(script: &str, curl: bool, wget: bool) -> String {
    match script.strip_prefix("curl -fsSL ") {
        Some(rest) if !curl && wget => format!("wget -qO- {rest}"),
        _ => script.to_string(),
    }
}

/// What runs a vendor's install script. The script is fetched apart from
/// running it, so a failure says which; the fetch gets one more try, in TLS
/// 1.2, which an older Windows leaves off. No page is parsed by Internet
/// Explorer, which 5.1 otherwise wants and which can be missing or ask first.
/// A web page in the script's place, as a blocked region answers with, is
/// never run.
///
/// Whatever went wrong is then printed, one tab-separated line an error behind
/// [`REPORT`], by the names and codes PowerShell gives it, which are the same
/// in every language. Printed, since a file has nowhere to go on a full disk.
/// Property reads alone, no method calls: Windows refuses those where it runs
/// scripts in constrained language, one of the failures to report. The
/// script's strict mode outlives it, so the report turns that off in a scope of
/// its own and is caught whole: an error thrown out of `finally` would fail an
/// install that worked.
#[cfg(windows)]
const RUN_SCRIPT: &str = r#"
try{[Net.ServicePointManager]::SecurityProtocol=[Net.ServicePointManager]::SecurityProtocol -bor 3072}catch{}
try{[Console]::OutputEncoding=New-Object Text.UTF8Encoding $false}catch{}
$ProgressPreference='SilentlyContinue'
$PSDefaultParameterValues['Invoke-WebRequest:UseBasicParsing']=$true
$drayBase=$Error.Count
$drayCaught=$null
$drayStep='fetch'
try{
  $drayScript=$env:DRAY_INSTALL_SCRIPT
  if(-not $drayScript){
    try{$drayScript=Invoke-RestMethod -UseBasicParsing -TimeoutSec 60 $env:DRAY_INSTALL_URL}
    catch{Start-Sleep 2;$drayScript=Invoke-RestMethod -UseBasicParsing -TimeoutSec 60 $env:DRAY_INSTALL_URL}
    if($drayScript -isnot [string] -or $drayScript -match '^\s*<'){$drayStep='page';throw 'The server answered with a web page, not an installer'}
  }
  $drayStep='run'
  $drayBase=$Error.Count
  Invoke-Expression $drayScript
}catch{$drayCaught=$_;throw}finally{
  &{Set-StrictMode -Off;$ErrorActionPreference='SilentlyContinue';try{@("$drayStep`t$($ExecutionContext.SessionState.LanguageMode)")+@(@($drayCaught)+@($Error|Select-Object -First ($Error.Count-$drayBase))|Where-Object{$_}|Select-Object -First 20|ForEach-Object{
    $e=$_.Exception
    "$($_.FullyQualifiedErrorId -replace '\s+',' ')`t$($e.Status)`t$($e.InnerException.Status)`t$($e.HResult)`t$($e.InnerException.HResult)`t$($e.InnerException.InnerException.HResult)`t$($e.Message -replace '\s+',' ')"
  })|ForEach-Object{Microsoft.PowerShell.Utility\Write-Host "dray-report`t$_"}}catch{}}
}
"#;

/// Opens each line of [`RUN_SCRIPT`]'s report.
#[cfg(any(windows, test))]
const REPORT: &str = "dray-report\t";

/// The vendor's install, inside [`RUN_SCRIPT`].
#[cfg(windows)]
fn installer(script: &str) -> Command {
    let mut command = crate::platform::powershell();
    match script.strip_prefix("irm ").and_then(|s| s.strip_suffix(" | iex")) {
        Some(url) => command.env("DRAY_INSTALL_URL", url).env_remove("DRAY_INSTALL_SCRIPT"),
        None => command.env("DRAY_INSTALL_SCRIPT", script),
    };
    command
        // Interactive, on a pipe closed at once: a script that checks for a
        // terminal finds none and takes its defaults, and one that asks
        // anyway, as pi's does about PATH, reads an empty answer, its
        // default. NUL reads as a console to .NET, and -NonInteractive turns
        // that unguarded question into a failure after pi is installed.
        .args(["-Command", RUN_SCRIPT])
        .stdin(Stdio::piped());
    command
}

/// What [`RUN_SCRIPT`] reported: where it stopped, what kind of error it was,
/// and PowerShell's whole message, where its printed one is wrapped mid-word.
#[cfg(any(windows, test))]
struct Report {
    step: InstallStep,
    kind: ErrorKind,
    message: Option<String>,
}

/// `None` where PowerShell was stopped before it could report.
#[cfg(any(windows, test))]
fn read_report(printed: &str) -> Option<Report> {
    // Not at a line's start alone: a script can leave its last line open.
    let mut lines = printed.lines().filter_map(|line| line.split_once(REPORT)).map(|(_, line)| line).peekable();
    lines.peek()?;
    let mut head = lines.next().unwrap_or_default().split('\t');
    let stage = head.next().unwrap_or_default();
    let constrained = head.next().is_some_and(|mode| mode.trim() == "ConstrainedLanguage");
    let step = if stage == "run" { InstallStep::RunScript } else { InstallStep::FetchScript };
    let errors: Vec<Vec<&str>> = lines.map(|line| line.splitn(7, '\t').collect()).collect();
    let message = errors.first().and_then(|e| e.get(6)).map(|m| m.trim().to_string()).filter(|m| !m.is_empty());
    let kind = match stage {
        "page" => ErrorKind::Refused,
        _ => cause(errors.iter().map(|e| reported_kind(e, constrained))).unwrap_or_else(|| {
            if constrained && !errors.is_empty() {
                return ErrorKind::BlockedByPolicy;
            }
            let missing = errors.first().is_some_and(|e| e[0].starts_with("CommandNotFoundException"));
            if missing { ErrorKind::MissingCommand } else { ErrorKind::Unknown }
        }),
    };
    Some(Report { step, kind, message })
}

/// What stopped a script, out of its errors newest first: the newest known,
/// unless an older one explains it. Grok's script answers a full disk or a
/// dropped download by trying an address that is not there.
#[cfg(any(windows, test))]
fn cause(kinds: impl Iterator<Item = ErrorKind>) -> Option<ErrorKind> {
    let known: Vec<ErrorKind> = kinds.filter(|kind| *kind != ErrorKind::Unknown).collect();
    let newest = known.first().copied()?;
    let find = |wanted: &dyn Fn(ErrorKind) -> bool| known.iter().copied().find(|kind| wanted(*kind));
    find(&|kind| matches!(kind, ErrorKind::DiskFull | ErrorKind::Antivirus))
        .or_else(|| (newest == ErrorKind::Refused).then(|| find(&ErrorKind::is_network)).flatten())
        .or(Some(newest))
}

/// The kind of one reported error: its id, its .NET statuses, then its codes.
#[cfg(any(windows, test))]
fn reported_kind(error: &[&str], constrained: bool) -> ErrorKind {
    let field = |n: usize| error.get(n).copied().unwrap_or_default();
    let id = field(0);
    if id.contains("ScriptContainedMaliciousContent") {
        return ErrorKind::Antivirus;
    }
    if constrained && id.contains("ConstrainedLanguage") || id.contains("UnauthorizedAccess") && id.contains("Security") {
        return ErrorKind::BlockedByPolicy;
    }
    for status in [field(1), field(2)] {
        let kind = match status {
            "NameResolutionFailure" | "ConnectFailure" | "ProxyNameResolutionFailure" => ErrorKind::Offline,
            "SecureChannelFailure" | "TrustFailure" => ErrorKind::Tls,
            "ProtocolError" => ErrorKind::Refused,
            "Timeout" => ErrorKind::TimedOut,
            "ConnectionClosed" | "ReceiveFailure" | "SendFailure" | "KeepAliveFailure" | "RequestCanceled" => ErrorKind::ConnectionLost,
            _ => continue,
        };
        return kind;
    }
    [3, 4, 5]
        .into_iter()
        .filter_map(|n| field(n).trim().parse::<i32>().ok())
        .map(ErrorKind::from_exit)
        .find(|kind| *kind != ErrorKind::Unknown)
        .unwrap_or(ErrorKind::Unknown)
}

/// A failed installer's reason: its newest line that says something. Colour
/// codes come out first, since OpenCode ends on a bare `ESC[0m`, and so does
/// PowerShell's error furniture (`At line:1`, `+ ~~~`, `+ CategoryInfo`),
/// which follows the one line naming what went wrong. A progress bar redraws
/// its line on a bare `\r`, so only what it last drew counts: fx erases its own.
/// npm signs off with where its log is, which names nothing either.
fn reason(text: &str) -> Option<String> {
    text.lines()
        .map(|line| crate::title::readable(line.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default()))
        .filter(|line| !line.is_empty() && !line.starts_with('+') && !line.starts_with("At line:") && !line.contains("A complete log of this run"))
        .next_back()
}

/// Why there is nothing to run, with the vendor's page where there is one: fx
/// has no Windows build.
fn no_installer(harness: Harness) -> String {
    if !harness.runs_here() {
        return format!("{} runs on macOS and Linux only", harness.label());
    }
    match harness.docs_url() {
        "" => format!("Dray can't install {}", harness.label()),
        docs => format!("Dray can't install {} here. Install it yourself: {docs}", harness.label()),
    }
}

#[derive(Serialize, TS, Clone)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AgentUpdate {
    pub(crate) harness: Harness,
    pub(crate) label: String,
    pub(crate) current: String,
    pub(crate) latest: String,
}

/// One agent's answer. `update` is `None` where it is current or not installed.
#[derive(Serialize, TS)]
#[ts(export, export_to = "events.ts")]
pub struct AgentCheck {
    pub(crate) harness: Harness,
    pub(crate) update: Option<AgentUpdate>,
}

/// Every agent that could be asked. One that could not is **absent**, never
/// "current": the caller keeps its last answer for it, so a flaky endpoint
/// neither hides a known update nor invents one.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn check_agent_updates() -> Vec<AgentCheck> {
    let checks = Harness::ALL.map(|harness| (harness, tokio::spawn(check(harness))));
    let mut out = Vec::new();
    for (harness, check) in checks {
        if let Ok(Ok(update)) = check.await {
            out.push(AgentCheck { harness, update });
        }
    }
    out
}

/// Runs the agent's own updater, then asks again.
///
/// `Ok(None)` is the ordinary success: the recheck finds nothing behind. An
/// `Ok(Some)` means the updater exited cleanly and the version did not move —
/// an install it declines to manage, say — which the caller draws as still
/// behind rather than as a success. `Err` carries the CLI's own last
/// line, the only thing that names which step failed.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn update_agent(harness: Harness) -> Result<Option<AgentUpdate>, String> {
    let _held = crate::agent_upkeep::hold_sends(harness).await;
    run_update(harness).await
}

/// [`update_agent`] for a caller already holding the agent's sends.
pub(crate) async fn run_update(harness: Harness) -> Result<Option<AgentUpdate>, String> {
    let bin = binpath::agent_binary(harness).await;
    if !bin.is_absolute() {
        return Err(format!("{} is not installed", harness.label()));
    }
    // The app's button, this server's own round and a row's Update agents can
    // each ask, and two updaters on one agent overwrite each other's files.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let _updating = crate::idle::Updating::start();
    let mut updater = command(&bin);
    updater.args(update_args(harness));
    let copies = copies_of(harness).await.map_err(|err| format!("{err:#}"))?;
    let output = run_updater(updater, &bin, harness.label(), copies, UPDATE_TIMEOUT, CLEAN_UP).await?;

    if !output.status.success() {
        // stderr last, since that is where the reason usually is.
        let text = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return Err(reason(&text).unwrap_or_else(|| format!("{} update failed", harness.label())));
    }
    leave_old_version(harness).await;
    // "Updated" is read back, never assumed, so a recheck that cannot answer
    // is a failure rather than the success its silence would look like.
    check(harness)
        .await
        .map_err(|()| format!("{} updated, but its new version could not be read", harness.label()))
}

/// Where an agent is copied to before its update. One still there afterwards
/// means the agent may be half replaced; the next update to succeed clears it.
async fn copies_of(harness: Harness) -> anyhow::Result<std::path::PathBuf> {
    Ok(crate::store::get_home_app_dir().await?.join("agent-keep").join(harness.wire_name()))
}

/// Runs an updater to its end, or stops it at `limit` with everything it
/// started and puts back the files it was partway through replacing.
async fn run_updater(
    mut updater: Command,
    bin: &std::path::Path,
    label: &str,
    copies: std::path::PathBuf,
    limit: Duration,
    clean_up: Duration,
) -> Result<std::process::Output, String> {
    let kept = {
        let (bin, copies) = (bin.to_path_buf(), copies.clone());
        tokio::task::spawn_blocking(move || Kept::take(&bin, &copies)).await.map_err(|err| err.to_string())?
    }
    .map_err(|err| format!("could not copy {label} before updating: {err}"))?;

    let failed = |err: std::io::Error| format!("could not run {label}: {err}");
    let (mut child, mut tree) = Tree::spawn(updater.stdout(Stdio::piped()).stderr(Stdio::piped())).map_err(failed)?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());

    let stop_at = tokio::time::Instant::now() + limit;
    let mut tick = tokio::time::interval(WATCH_EVERY.min(limit / 4));
    let status = loop {
        tokio::select! {
            biased;
            status = child.wait() => break Some(status.map_err(failed)?),
            _ = tokio::time::sleep_until(stop_at) => break None,
            _ = tick.tick() => tree.look().await,
        }
    };
    if let Some(status) = status {
        drop(kept);
        if status.success() {
            let _ = agent_keep::remove(&copies);
        }
        return Ok(std::process::Output { status, stdout: collect(stdout).await, stderr: collect(stderr).await });
    }
    let minutes = match limit.as_secs().div_ceil(60) {
        1 => "1 minute".to_string(),
        n => format!("{n} minutes"),
    };
    // Files put back under a live updater would only be written over again.
    if !tree.stop(&mut child, clean_up).await {
        kept.leave();
        return Err(format!("still running after {minutes} and could not be stopped"));
    }
    let put_back = tokio::task::spawn_blocking(move || kept.put_back()).await;
    let whole = matches!(put_back, Ok(Ok(())));
    if !whole {
        eprintln!("[agents] {label}'s files after a stopped update: {put_back:?}");
    }
    Err(match whole && runs(bin).await {
        true => format!("stopped after {minutes}"),
        false => format!("stopped after {minutes}. {label} needs reinstalling"),
    })
}

/// Whether the agent still starts, asked the cheapest thing it answers.
async fn runs(bin: &std::path::Path) -> bool {
    let asked = tokio::time::timeout(CHECK_TIMEOUT, command(bin).arg("--version").output()).await;
    matches!(asked, Ok(Ok(out)) if out.status.success())
}

/// Stops what still runs the version an update replaced and has nothing going
/// on: each session's next message then starts on the new one.
async fn leave_old_version(harness: Harness) {
    crate::harness::warm::drop_agent(harness).await;
    crate::session::manager().retire_idle(harness).await;
    if harness == Harness::OpenCode {
        crate::harness::opencode::service::updated().await;
    }
}

/// Runs an installer to its end. It is cut off once its whole process tree has
/// moved no bytes for [`INSTALL_STALL`], or at [`INSTALL_CAP`], and then
/// killed whole: a vendor script hands the download and setup to children of
/// its own, which killing the shell alone left running.
async fn run_watched(command: Command, label: &str) -> Result<std::process::Output, InstallError> {
    run_watched_with(command, label, INSTALL_STALL, INSTALL_CAP, WATCH_EVERY).await
}

async fn run_watched_with(
    mut command: Command,
    label: &str,
    stall: Duration,
    cap: Duration,
    every: Duration,
) -> Result<std::process::Output, InstallError> {
    let io = |err: std::io::Error| {
        InstallError::saying(InstallStep::RunScript, ErrorKind::from_io(&err), format!("could not install {label}: {err}"))
    };
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(io)?;
    // Closed at once, as `output()` does: see `installer` on Windows.
    drop(child.stdin.take());
    let pid = child.id();
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());

    let started = Instant::now();
    let (mut last, mut moved_at) = (None, started);
    let mut tick = tokio::time::interval(every);
    let status = loop {
        tokio::select! {
            status = child.wait() => break status.map_err(io)?,
            _ = tick.tick() => {
                let bytes = match pid {
                    Some(pid) => tokio::task::spawn_blocking(move || crate::platform::tree_io_bytes(pid)).await.ok().flatten(),
                    None => None,
                };
                if bytes.is_some() && bytes != last {
                    (last, moved_at) = (bytes, Instant::now());
                }
                let stalled = bytes.is_some() && moved_at.elapsed() >= stall;
                if stalled || started.elapsed() >= cap {
                    if let Some(pid) = pid {
                        let _ = tokio::task::spawn_blocking(move || crate::platform::kill_tree(pid)).await;
                    }
                    let _ = child.kill().await;
                    let minutes = |d: Duration| d.as_secs().div_ceil(60);
                    let (kind, said) = if stalled {
                        (ErrorKind::Stalled, format!("{label} install stalled: nothing downloaded for {} minutes", minutes(stall)))
                    } else {
                        (ErrorKind::TimedOut, format!("{label} install took too long ({} minutes)", minutes(started.elapsed())))
                    };
                    return Err(InstallError::saying(InstallStep::RunScript, kind, said));
                }
            }
        }
    };
    Ok(std::process::Output { status, stdout: collect(stdout).await, stderr: collect(stderr).await })
}

type Drained = (tokio::task::JoinHandle<()>, std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

/// Reads a pipe in the background into a buffer that keeps every chunk read,
/// so a read cut short still answers what came before.
fn drain(pipe: Option<impl tokio::io::AsyncRead + Unpin + Send + 'static>) -> Drained {
    let read = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let into = read.clone();
    let task = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let Some(mut pipe) = pipe else { return };
        let mut chunk = [0u8; 8192];
        while let Ok(n) = pipe.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            into.lock().unwrap().extend_from_slice(&chunk[..n]);
        }
    });
    (task, read)
}

/// What was read off a pipe once its process ended. A child left running, an
/// updater say, can hold the pipe open past that: take what came, not until it
/// closes.
async fn collect((task, read): Drained) -> Vec<u8> {
    let abort = task.abort_handle();
    let _ = tokio::time::timeout(Duration::from_secs(5), task).await;
    abort.abort();
    std::mem::take(&mut *read.lock().unwrap())
}

/// The same updater, in Terminal, for when the in-app run failed and the reader
/// wants to watch it or answer something it asked. The vendor's installer where
/// the agent needs reinstalling, since its updater is the agent itself.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn update_agent_in_terminal(harness: Harness) -> Result<(), String> {
    let bin = binpath::agent_binary(harness).await;
    let half_replaced = copies_of(harness).await.is_ok_and(|copies| copies.exists());
    if !harness.install_command().is_empty() && (half_replaced || !runs(&bin).await) {
        return install_agent_in_terminal(harness).await;
    }
    // The enriched `PATH` rides the line: Terminal inherits launchd's when Dray
    // was opened from the Dock, where pi's `env node` and npm are not found.
    let mut line = format!(
        "PATH={} {}",
        crate::apps::sh_quote(&agent_path(&bin)),
        crate::apps::sh_quote(&bin.to_string_lossy())
    );
    for arg in update_args(harness) {
        line.push(' ');
        line.push_str(arg);
    }
    crate::apps::run_in_terminal(&line, "").await
}

/// Runs the vendor's installer for an agent that is not on this machine, then
/// drops the cached miss so it reads as installed at once. `Err` says why not,
/// in the installer's own last line where Dray can't tell.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn install_agent(harness: Harness) -> Result<(), String> {
    remember(OnboardingStep::AgentInstall, Some(harness), install(harness).await)
}

async fn install(harness: Harness) -> Result<(), InstallError> {
    let script = harness.install_command();
    if script.is_empty() {
        let kind = if harness.runs_here() { ErrorKind::NoInstaller } else { ErrorKind::Unsupported };
        return Err(InstallError::saying(InstallStep::Prepare, kind, no_installer(harness)));
    }
    // Asked after the wait, so a second Install of the same agent, from a
    // reloaded onboarding say, finds the first one's work rather than racing
    // it over the same files.
    let _turn = crate::tool_install::one_at_a_time().await;
    if !binpath::agent_installed(harness).await {
        #[cfg(target_os = "linux")]
        if needs_curl(harness) {
            crate::tool_install::install_curl().await.map_err(|err| err.needed_by(harness, "curl", InstallStep::Curl))?;
        }
        // pi's install.ps1 installs Node.js only when it can ask.
        #[cfg(windows)]
        if harness == Harness::Pi {
            crate::tool_install::ensure_node().await.map_err(|err| err.needed_by(harness, "Node.js", InstallStep::Node))?;
        }
        let mut ran = run_installer(script, harness.label()).await;
        // A download cut off gets one more try. The fetch has had its own.
        if ran.as_ref().is_err_and(|err| err.step == InstallStep::RunScript && err.kind == ErrorKind::ConnectionLost) {
            ran = run_installer(script, harness.label()).await;
        }
        ran?;
    }
    if recheck_agent(harness).await {
        Ok(())
    } else {
        Err(crate::tool_install::not_found(harness.label()))
    }
}

#[cfg(windows)]
async fn run_installer(script: &str, label: &str) -> Result<(), InstallError> {
    let output = run_watched(installer(script), label).await?;
    if output.status.success() {
        return Ok(());
    }
    let printed = printed(&output);
    let report = read_report(&printed);
    let printed: String = printed.lines().flat_map(|line| [line.split(REPORT).next().unwrap_or_default(), "\n"]).collect();
    let Some(Report { step, kind, message }) = report else {
        // Stopped before it could say anything: by antivirus, or a policy.
        return Err(failed(InstallStep::RunScript, &printed, label));
    };
    let kind = if kind == ErrorKind::Unknown { ErrorKind::from_npm(&printed) } else { kind };
    if kind != ErrorKind::Unknown {
        return Err(InstallError::known(step, kind, label));
    }
    let said = message.or_else(|| reason(&printed)).unwrap_or_else(|| format!("{label} install failed"));
    Err(InstallError::saying(step, ErrorKind::from_words(&format!("{said}\n{printed}")), said))
}

#[cfg(not(windows))]
async fn run_installer(script: &str, label: &str) -> Result<(), InstallError> {
    let output = run_watched(installer(script), label).await?;
    if output.status.success() {
        return Ok(());
    }
    let printed = printed(&output);
    if let Some(kind) = fetch_failure(&printed) {
        return Err(InstallError::known(InstallStep::FetchScript, kind, label));
    }
    Err(failed(InstallStep::RunScript, &printed, label))
}

fn printed(output: &std::process::Output) -> String {
    format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

/// A failure known by what the installer printed alone.
fn failed(step: InstallStep, printed: &str, label: &str) -> InstallError {
    let npm = ErrorKind::from_npm(printed);
    if npm != ErrorKind::Unknown {
        return InstallError::known(step, npm, label);
    }
    let said = reason(printed).unwrap_or_else(|| format!("{label} install failed"));
    InstallError::saying(step, ErrorKind::from_words(printed), said)
}

/// The installer in Terminal, for when the in-app run failed. On Windows a
/// PowerShell window, since the command is PowerShell there, or the vendor's
/// page where it publishes no installer.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn install_agent_in_terminal(harness: Harness) -> Result<(), String> {
    #[cfg(windows)]
    return match (harness.install_command(), harness.docs_url()) {
        ("", "") => Err(no_installer(harness)),
        ("", docs) => crate::apps::open_url(docs).await,
        (command, _) => crate::apps::run_in_powershell(command).await,
    };
    // curl first, under sudo, where the installer needs it and it is missing.
    #[cfg(target_os = "linux")]
    if needs_curl(harness) {
        if let Some(curl) = crate::tool_install::curl_terminal_line() {
            return crate::apps::run_in_terminal(&format!("{curl} && {}", harness.install_command()), "").await;
        }
    }
    #[cfg(not(windows))]
    crate::apps::run_in_terminal(harness.install_command(), "").await
}

/// Looks for the agent again rather than answering from the cache, for one the
/// reader may have just installed in Terminal.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn recheck_agent(harness: Harness) -> bool {
    binpath::forget_agent(harness).await;
    binpath::agent_installed(harness).await
}

pub(crate) fn update_args(harness: Harness) -> &'static [&'static str] {
    match harness {
        Harness::ClaudeCode => &["update"],
        Harness::Codex => &["update"],
        Harness::Pi => &["update", "--self"],
        Harness::Omp => &["update"],
        Harness::Fx => &["upgrade"],
        Harness::Grok => &["update"],
        Harness::OpenCode => &["upgrade"],
        Harness::Antigravity => &["update"],
        Harness::Acp(_) | Harness::Other(_) => &[],
    }
}

fn command(bin: &std::path::Path) -> Command {
    let mut command = crate::binpath::command(bin);
    // `agent_path` because pi is a `node` script and its updater runs npm, and
    // a Dock-launched bundle has neither on launchd's `PATH`.
    command
        .env("PATH", agent_path(bin))
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

/// `Err` where the answer could not be read; `Ok(None)` where the agent is
/// current, not installed, or not Dray's to update.
async fn check(harness: Harness) -> Result<Option<AgentUpdate>, ()> {
    if !binpath::agent_installed(harness).await {
        return Ok(None);
    }
    let bin = binpath::agent_binary(harness).await;
    // The copy inside ChatGPT.app is updated by that app, and `codex update`
    // would install a second one beside it rather than touch it.
    if bin == std::path::Path::new(binpath::CHATGPT_APP_CODEX) {
        return Ok(None);
    }
    // `latest.txt` is the stable channel's; a reader on fx's dev channel is
    // ahead of it by design, and telling them to "update" would be wrong. Not
    // Dray's to update, which is `None` — answered as unreadable it left a
    // stale "behind" row standing from before they switched.
    if harness == Harness::Fx && fx_channel().as_deref() == Some("dev") {
        return Ok(None);
    }
    let (current, latest) = tokio::time::timeout(CHECK_TIMEOUT, versions(harness, &bin))
        .await
        .ok()
        .flatten()
        .ok_or(())?;
    Ok(newer(&latest, &current).then(|| AgentUpdate {
        harness,
        label: harness.label().to_string(),
        current,
        latest,
    }))
}

/// Installed and latest, or `None` where either could not be read.
async fn versions(harness: Harness, bin: &std::path::Path) -> Option<(String, String)> {
    if harness == Harness::Grok {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Check {
            current_version: String,
            latest_version: String,
        }
        let out = command(bin).args(["update", "--check", "--json"]).output().await.ok()?;
        let check: Check = serde_json::from_slice(&out.stdout).ok()?;
        return Some((check.current_version, check.latest_version));
    }

    let out = command(bin).arg("--version").output().await.ok()?;
    let current = version_in(&String::from_utf8_lossy(&out.stdout))?;
    let latest = vendor_latest(harness, &current, &claude_channel()).await?;
    Some((current, latest))
}

/// The newest release `harness`'s vendor has out, asked of the source its own
/// updater reads and with no binary here, so a sandbox base's agents can be
/// measured with no sandbox started. `current` picks OpenCode's package, and
/// `claude_channel` is the `autoUpdatesChannel` where Claude Code is installed.
pub(crate) async fn vendor_latest(harness: Harness, current: &str, claude_channel: &str) -> Option<String> {
    let latest = match harness {
        Harness::ClaudeCode => get(&format!("https://downloads.claude.ai/claude-code-releases/{claude_channel}")).await?,
        Harness::Codex => json_version("https://registry.npmjs.org/@openai/codex/latest").await?,
        Harness::Pi => json_version("https://pi.dev/api/latest-version").await?,
        // omp's installer and `omp update` both follow this package.
        Harness::Omp => json_version("https://registry.npmjs.org/@oh-my-pi/pi-coding-agent/latest").await?,
        Harness::Fx => get("https://releases.fx.sh/latest.txt").await?,
        // The channel file its installer reads.
        Harness::Grok => get("https://x.ai/cli/stable").await?,
        // `opencode-ai` is OpenCode 1 alone; 2 ships as `@opencode/cli`. Read
        // off the one running, so 2 is never told to "update" to 1.19.
        Harness::OpenCode if parse(current).is_some_and(|(major, _, _)| major < 2) => {
            json_version("https://registry.npmjs.org/opencode-ai/latest").await?
        }
        Harness::OpenCode => json_version("https://registry.npmjs.org/@opencode/cli/latest").await?,
        // The manifest Google's own installer reads; every platform's names
        // the same version.
        Harness::Antigravity => {
            json_version("https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/linux_amd64.json")
                .await?
        }
        Harness::Acp(_) | Harness::Other(_) => return None,
    };
    version_in(&latest)
}

/// Claude Code's own `autoUpdatesChannel`, so a reader on `stable` is not told
/// to update toward a `latest` that `claude update` will never install.
fn claude_channel() -> String {
    std::env::home_dir()
        .and_then(|home| std::fs::read_to_string(home.join(".claude/settings.json")).ok())
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|v| v.get("autoUpdatesChannel")?.as_str().map(String::from))
        .filter(|c| c == "stable" || c == "latest")
        .unwrap_or_else(|| "latest".to_string())
}

fn fx_channel() -> Option<String> {
    let raw = std::fs::read_to_string(std::env::home_dir()?.join(".fx/settings.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    v.get("update_channel")?.as_str().map(String::from)
}

async fn get(url: &str) -> Option<String> {
    let response = crate::http()
        .get(url)
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    response.text().await.ok()
}

async fn json_version(url: &str) -> Option<String> {
    let body: serde_json::Value = serde_json::from_str(&get(url).await?).ok()?;
    body.get("version")?.as_str().map(String::from)
}

/// The first `x.y.z` in a line, which is how all five spell it — `2.1.280 (Claude
/// Code)`, `codex-cli 0.156.1`, `v0.0.10`.
pub(crate) fn version_in(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find(|word| parse(word).is_some())
        .map(|word| word.trim_matches('.').to_string())
}

pub(crate) fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.trim_matches('.').split('.').map(|p| p.parse::<u64>().ok());
    let triple = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(triple)
}

// ponytail: numeric x.y.z only, prerelease suffixes ignored — none of the five
// publish one on the channels read here; reach for the `semver` crate if one does.
pub(crate) fn newer(latest: &str, current: &str) -> bool {
    matches!((parse(latest), parse(current)), (Some(l), Some(c)) if l > c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Onboarding's Install for the agent `DRAY_LIVE_AGENT` names, for real,
    /// then the same process finding and running it. Run per agent by
    /// `onboarding-windows.yml`.
    #[tokio::test]
    #[ignore = "installs an agent for real"]
    async fn live_install_is_found_and_runs() {
        let name = std::env::var("DRAY_LIVE_AGENT").expect("DRAY_LIVE_AGENT names the agent");
        let harness: Harness = serde_json::from_value(serde_json::json!(name)).unwrap();
        let before = binpath::agent_installed(harness).await;
        let result = install_agent(harness).await;
        if !harness.runs_here() {
            let error = result.unwrap_err();
            assert!(error.contains("macOS and Linux only"), "{error}");
            println!("{name}: not offered here ({error})");
            return;
        }
        let named = crate::install_error::latest(OnboardingStep::AgentInstall, Some(harness));
        result.unwrap_or_else(|err| panic!("{err}\nreported as {named:?}"));
        let bin = binpath::agent_binary(harness).await;
        assert!(bin.is_absolute(), "{name} not found after install");
        let out = binpath::command(&bin).arg("--version").env("PATH", agent_path(&bin)).output().await.unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{name} --version: {said} {}", String::from_utf8_lossy(&out.stderr));
        println!("{name}: installed before: {before}; at {}; {}", bin.display(), said.trim());

        // The sign-in terminal's own line, from this process's `PATH`, which
        // predates the install: PowerShell on Windows, never Git Bash.
        let line = crate::apps::agent_line(&bin, "--version", "");
        let shell = if cfg!(windows) { ["powershell", "-NoProfile", "-Command"] } else { ["/bin/sh", "-c", ""] };
        let mut terminal = std::process::Command::new(shell[0]);
        terminal.args(shell[1..].iter().filter(|a| !a.is_empty())).arg(&line).stdin(Stdio::null());
        let out = terminal.output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{name}'s terminal line: {said} {}", String::from_utf8_lossy(&out.stderr));
        println!("{name}: its terminal line runs: {}", said.trim());

        // Its installer again over the top, stopped ever later on the way.
        for seconds in [2, 5, 10, 20, 40] {
            let copies = std::env::temp_dir().join(format!("dray-live-{}", uuid::Uuid::new_v4()));
            let script = harness.install_command();
            let ended = run_updater(installer(script), &bin, name.as_str(), copies, Duration::from_secs(seconds), CLEAN_UP).await;
            let ended = ended.map(|out| format!("finished, {}", out.status));
            println!("{name}: reinstalled for {seconds}s: {ended:?}");
            assert!(runs(&bin).await, "{name} no longer runs");
            match ended {
                Ok(_) => break,
                Err(said) => assert_eq!(said, "stopped after 1 minute"),
            }
        }
    }

    fn sh(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    /// An installer that moves no bytes is stopped at the stall, children
    /// and all, long before the cap.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_silent_installer_is_stopped_as_stalled_with_its_children() {
        let marker = std::env::temp_dir().join(format!("dray-stall-{}", uuid::Uuid::new_v4()));
        let script = format!("sleep 60 & echo $! > {}; wait", marker.display());
        let err = run_watched_with(sh(&script), "Test", Duration::from_secs(2), Duration::from_secs(60), Duration::from_millis(250))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("install stalled"), "{err}");
        let sleeper: u32 = std::fs::read_to_string(&marker).unwrap().trim().parse().unwrap();
        let _ = std::fs::remove_file(&marker);
        std::thread::sleep(Duration::from_millis(200));
        // Gone, or a zombie its killed parent left for init to reap.
        let state = std::fs::read_to_string(format!("/proc/{sleeper}/stat")).unwrap_or_default();
        assert!(state.is_empty() || state.contains(") Z "), "the installer's child outlived it: {state}");
    }

    /// One that keeps writing is left alone past the stall, and its output
    /// comes back whole.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_downloading_installer_is_never_stalled() {
        let script = "for i in 1 2 3 4 5 6 7 8; do head -c 65536 /dev/zero > /dev/null; sleep 0.4; done; echo done";
        let out = run_watched_with(sh(script), "Test", Duration::from_secs(1), Duration::from_secs(60), Duration::from_millis(200))
            .await
            .unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "done");
    }

    /// A child the installer leaves running, holding its output open, does not
    /// hold the answer past the installer's own exit.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_child_left_running_does_not_hold_the_answer() {
        let cap = Duration::from_secs(600);
        let out = run_watched_with(sh("sleep 600 & echo $!"), "Test", cap, cap, Duration::from_secs(1)).await.unwrap();
        let left: u32 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
        assert!(!stopped(left), "answered only once the child had ended");
        crate::platform::kill(left);
    }

    /// Where no bytes can be counted, the cap still ends it.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_cap_ends_what_the_stall_cannot() {
        let err = run_watched_with(sh("sleep 30"), "Test", Duration::from_secs(600), Duration::from_secs(1), Duration::from_millis(200))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("took too long"), "{err}");
    }

    #[cfg(windows)]
    fn ps(script: &str) -> Command {
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-Command", script]).creation_flags(crate::platform::CREATE_NO_WINDOW);
        command
    }

    /// Windows' I/O counters, tree and kill: a hidden PowerShell waiting on a
    /// child that does nothing is stopped as stalled, and the child with it.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_silent_installer_is_stopped_as_stalled_on_windows() {
        let marker = std::env::temp_dir().join(format!("dray-stall-{}", uuid::Uuid::new_v4()));
        let script = format!(
            "$p = Start-Process powershell -ArgumentList '-NoProfile','-Command','Start-Sleep 120' -WindowStyle Hidden -PassThru; Set-Content -Path '{}' -Value $p.Id; $p.WaitForExit()",
            marker.display()
        );
        let started = Instant::now();
        let err = run_watched_with(ps(&script), "Test", Duration::from_secs(6), Duration::from_secs(120), Duration::from_millis(500))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("install stalled"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(40), "{:?}", started.elapsed());
        let child: u32 = std::fs::read_to_string(&marker).unwrap().trim().parse().unwrap();
        let _ = std::fs::remove_file(&marker);
        assert!(!crate::platform::pid_alive(child), "the installer's child outlived it");
    }

    /// One writing a little at a time is left alone past the stall.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_writing_installer_is_never_stalled_on_windows() {
        let script = "$f = Join-Path $env:TEMP ('dray-io-' + [guid]::NewGuid()); 1..16 | ForEach-Object { [IO.File]::AppendAllText($f, ('x' * 65536)); Start-Sleep -Milliseconds 500 }; Remove-Item $f; 'done'";
        let out = run_watched_with(ps(script), "Test", Duration::from_secs(4), Duration::from_secs(120), Duration::from_millis(500))
            .await
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "done");
    }

    /// An agent installed as npm does it, whose `update` runs `script` with
    /// `$pkg` and `$bin` set, and its way in.
    #[cfg(unix)]
    fn npm_agent(script: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("dray-stopped-{}", uuid::Uuid::new_v4()));
        let pkg = root.join("lib/node_modules/@scope/agent");
        std::fs::create_dir_all(pkg.join("dist")).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(pkg.join("dist/version"), "1.0.0").unwrap();
        let cli = format!(
            "#!/bin/sh\nroot='{}'; pkg=$root/lib/node_modules/@scope/agent; bin=$root/bin/agent\nif [ \"$1\" = update ]; then\n{script}\nexit\nfi\ncat \"$pkg/dist/version\"\n",
            root.display()
        );
        crate::test_script::script(&pkg.join("cli"), &cli);
        std::os::unix::fs::symlink("../lib/node_modules/@scope/agent/cli", root.join("bin/agent")).unwrap();
        let bin = root.join("bin/agent");
        (root, bin)
    }

    #[cfg(unix)]
    async fn update_for(bin: &std::path::Path, limit: Duration, clean_up: Duration) -> Result<std::process::Output, String> {
        let mut updater = command(bin);
        updater.arg("update");
        updater.env("AWAY", std::env::current_exe().unwrap()).env("AWAY_ROOT", bin.parent().unwrap().parent().unwrap());
        let copies = bin.with_file_name("copies");
        run_updater(updater, bin, "Test", copies, limit, clean_up).await
    }

    /// [`update_for`] whose limit passes once the updater has made each of
    /// `made`, however long this machine takes to get there.
    #[cfg(unix)]
    async fn update_past_its_limit(bin: &std::path::Path, clean_up: Duration, made: &[std::path::PathBuf]) -> String {
        let limit = Duration::from_secs(60);
        let pass = async {
            while !made.iter().all(|file| std::fs::read_to_string(file).is_ok_and(|said| said.ends_with('\n'))) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            tokio::time::pause();
            tokio::time::advance(limit).await;
            tokio::time::resume();
        };
        tokio::join!(update_for(bin, limit, clean_up), pass).0.unwrap_err()
    }

    #[cfg(unix)]
    async fn pid_in(file: &std::path::Path) -> u32 {
        std::fs::read_to_string(file).unwrap().trim().parse().unwrap()
    }

    /// Gone, or a zombie waiting on whoever inherited it.
    #[cfg(unix)]
    fn stopped(pid: u32) -> bool {
        let out = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
        let state = String::from_utf8_lossy(&out.stdout).trim().to_string();
        state.is_empty() || state.starts_with('Z')
    }

    /// npm caught between moving the old version aside and linking the new one,
    /// deaf to an interrupt, with a helper in a session of its own.
    #[cfg(unix)]
    #[tokio::test]
    async fn an_update_past_its_limit_is_stopped_whole_and_the_agent_runs_as_before() {
        let (root, bin) = npm_agent(
            "trap '' INT\nmv \"$pkg\" \"${pkg%/*}/.agent-Ab12Cd34\"; rm \"$bin\"; mkdir -p \"$pkg/dist\"\n\
             echo 2.0. > \"$pkg/dist/version\"\nsh -c 'echo $$ > \"$0/child\"; sleep 60; touch \"$0/late\"' \"$root\" &\n\
             sh -c '\"$AWAY\" agent_updates::tests::leaves_its_group --ignored --exact &'\nwait; sleep 60",
        );
        let mut bystander = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        let helpers = [root.join("child"), root.join("away")];
        let err = update_past_its_limit(&bin, Duration::from_millis(600), &helpers).await;
        assert_eq!(err, "stopped after 1 minute");
        for helper in &helpers {
            assert!(stopped(pid_in(helper).await), "{helper:?} outlived the update");
        }
        assert!(!stopped(bystander.id()), "a program the update did not start was stopped");
        bystander.kill().unwrap();
        bystander.wait().unwrap();
        let said = command(&bin).output().await.unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout), "1.0.0");
        let scope: Vec<_> = std::fs::read_dir(root.join("lib/node_modules/@scope")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(scope, ["agent"], "what npm moved aside was left behind");
        assert!(!root.join("bin/copies").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Not a test: the helper in a session of its own, whose parent is already
    /// gone. This binary, since a Mac hides the environment of its own `perl`
    /// and `sleep`, and so the tag that finds one.
    #[cfg(unix)]
    #[test]
    #[ignore = "run by the test above"]
    fn leaves_its_group() {
        let Some(root) = std::env::var_os("AWAY_ROOT") else { return };
        // SAFETY: only makes this process a session of its own.
        assert!(unsafe { libc::setsid() } > 0);
        std::fs::write(std::path::Path::new(&root).join("away"), format!("{}\n", std::process::id())).unwrap();
        std::thread::sleep(Duration::from_secs(60));
    }

    /// Asked nicely first: npm takes its own half-done work back out.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_stopped_updater_gets_to_clean_up_after_itself() {
        let (root, bin) = npm_agent("trap 'sleep 1; touch \"$root/cleaned\"; exit 1' INT; echo > \"$root/on\"; while :; do sleep 0.1; done");
        let started = Instant::now();
        let clean_up = Duration::from_secs(600);
        update_past_its_limit(&bin, clean_up, &[root.join("on")]).await;
        assert!(root.join("cleaned").exists(), "killed before it could clean up");
        assert!(started.elapsed() < clean_up / 2, "waited on after it had ended");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// One that finishes keeps the new version, whatever it leaves running.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_finished_update_is_kept() {
        let (root, bin) = npm_agent("mkdir \"$root/bin/copies/earlier\"; printf 2.0.0 > \"$pkg/dist/version\"; sleep 600 & echo $! > \"$root/child\"; echo done");
        let out = update_for(&bin, Duration::from_secs(600), Duration::from_secs(1)).await.unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "done");
        let said = command(&bin).output().await.unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout), "2.0.0");
        assert!(!root.join("bin/copies").exists(), "a copy left by an earlier update is no longer needed");
        let left = pid_in(&root.join("child")).await;
        assert!(!stopped(left), "what a finished update left running was stopped");
        crate::platform::kill(left);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// One that was broken before says what is left to do.
    #[cfg(unix)]
    #[tokio::test]
    async fn an_agent_that_no_longer_runs_is_said_to_need_reinstalling() {
        let (root, bin) = npm_agent("sleep 60");
        let cli = root.join("lib/node_modules/@scope/agent/cli");
        let broken = std::fs::read_to_string(&cli).unwrap().replace("cat ", "exit 1; cat ");
        crate::test_script::script(&cli, &broken);
        let err = update_for(&bin, Duration::from_secs(1), Duration::from_secs(1)).await.unwrap_err();
        assert_eq!(err, "stopped after 1 minute. Test needs reinstalling");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Only a machine with wget and no curl is rewritten, and only the fetch.
    #[test]
    fn a_curl_less_machine_fetches_with_wget() {
        let claude = Harness::ClaudeCode.unix_install_command();
        assert_eq!(without_curl(claude, false, true), "wget -qO- https://claude.ai/install.sh | bash");
        assert_eq!(without_curl(claude, true, true), claude);
        assert_eq!(without_curl(claude, false, false), claude);
    }

    /// As Windows PowerShell 5.1 reports a script that failed under `iex`.
    #[test]
    fn a_powershell_failure_reads_as_its_error_line() {
        let text = "Downloading...\r\nExpand-Archive : The term 'Expand-Archive' is not recognized as the name of a cmdlet.\r\nAt line:1 char:33\r\n+ irm https://pi.dev/install.ps1 | iex\r\n+                                 ~~~\r\n    + CategoryInfo          : ObjectNotFound: (Expand-Archive:String) [], CommandNotFoundException\r\n    + FullyQualifiedErrorId : CommandNotFoundException\r\n\r\n";
        assert_eq!(
            reason(text).as_deref(),
            Some("Expand-Archive : The term 'Expand-Archive' is not recognized as the name of a cmdlet.")
        );
        assert_eq!(reason("failed\n\x1b[0m\n").as_deref(), Some("failed"));
        assert_eq!(reason("\n \n"), None);
        // fx 0.0.18, its folder read-only: the reason on stdout, its bar on stderr.
        let fx = "error: failed to replace binary (permission denied?)\n\nfx 0.0.18 -> 0.0.21\r\x1b[K18%\r\x1b[K100%\r\x1b[K";
        assert_eq!(reason(fx).as_deref(), Some("error: failed to replace binary (permission denied?)"));
    }

    /// A script that never arrived is a failure, where piped it was an empty
    /// one that ran clean. One that did still runs on the shell it names.
    #[cfg(not(windows))]
    #[tokio::test]
    async fn a_failed_fetch_is_not_an_install() {
        let err = run_installer("curl -fsSL http://127.0.0.1:9/x | bash", "Test").await.unwrap_err();
        assert_eq!((err.step, err.kind), (InstallStep::FetchScript, ErrorKind::Offline));
        run_installer("echo 'test -n \"$BASH_VERSION\" && [[ a == a ]]' | bash", "Test").await.unwrap();
        let err = run_installer("echo 'echo went wrong; exit 3' | sh", "Test").await.unwrap_err();
        assert_eq!((err.step, err.to_string().as_str()), (InstallStep::RunScript, "went wrong"));
        assert_eq!(fetch_failure("x\ndray-fetch-failed wget 8\n"), Some(ErrorKind::Refused));
        assert_eq!(fetch_failure("dray-fetch-failed curl 60"), Some(ErrorKind::Tls));
        assert_eq!(fetch_failure("curl: (6) Could not resolve host"), None);
    }

    /// Vendors' scripts turn strict mode on, which outlives them.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_strict_script_is_judged_by_its_own_end() {
        let strict = "Set-StrictMode -Version Latest;$ErrorActionPreference='Stop'";
        run_installer(&format!("{strict};'done'"), "Test").await.unwrap();
        run_installer(&format!("{strict};try{{Get-Item C:\\nope}}catch{{}};exit 0"), "Test").await.unwrap();
        let err = run_installer(&format!("{strict};throw 'Fatal: bad'"), "Test").await.unwrap_err();
        assert_eq!((err.step, err.to_string().as_str()), (InstallStep::RunScript, "Fatal: bad"));
        // Longer than a console's width, where PowerShell wraps its own errors.
        let err = run_installer("Write-Host 'open' -NoNewline;throw ('long '*60)", "Test").await.unwrap_err();
        assert_eq!(err.to_string(), "long ".repeat(60).trim());
    }

    /// Ids, statuses and codes as Windows PowerShell 5.1 gave them on a runner.
    #[test]
    fn a_reported_failure_reads_as_its_step_and_kind() {
        const WEB: &str = "WebCmdletWebResponseException,Microsoft.PowerShell.Commands.InvokeRestMethodCommand";
        const WRITTEN: &str = "Microsoft.PowerShell.Commands.WriteErrorException\t\t\t-2146233087\t\t\tFailed to get latest version: x";
        let report = |text: &str| {
            let printed: String = text.lines().map(|line| format!("{REPORT}{line}\r\n")).collect();
            read_report(&format!("Downloading...{printed}")).unwrap()
        };
        let read = |text: &str| {
            let report = report(text);
            (report.step, report.kind)
        };
        let run = |kind| (InstallStep::RunScript, kind);
        assert_eq!(
            read(&format!("fetch\tFullLanguage\r\n{WEB}\tNameResolutionFailure\t\t-2146233079\t\t\tThe remote name could not be resolved")),
            (InstallStep::FetchScript, ErrorKind::Offline)
        );
        assert_eq!(read("page\tFullLanguage\r\nThe server answered\t\t\t-2146233087\t\t\tThe server answered"), (InstallStep::FetchScript, ErrorKind::Refused));
        // Claude Code's script catches the cause and writes an error of its own.
        assert_eq!(read(&format!("run\tFullLanguage\r\n{WRITTEN}\r\n{WEB}\tNameResolutionFailure\t\t-2146233079\t\t\tx")), run(ErrorKind::Offline));
        assert_eq!(read(&format!("run\tFullLanguage\r\n{WEB}\tTrustFailure\t\t-2146233079\t-2146233087\t\tx")), run(ErrorKind::Tls));
        assert_eq!(read(&format!("run\tFullLanguage\r\n{WEB}\tConnectionClosed\t\t-2146233079\t\t\tx")), run(ErrorKind::ConnectionLost));
        // Grok's calls .NET itself, one exception further in.
        assert_eq!(read("run\tFullLanguage\r\nWebException\t\tNameResolutionFailure\t-2146233087\t-2146233079\t\tx"), run(ErrorKind::Offline));
        assert_eq!(read("run\tFullLanguage\r\nIOException\t\t\t-2146233087\t-2147024784\t\tx"), run(ErrorKind::DiskFull));
        assert_eq!(
            read("run\tFullLanguage\r\nNewItemUnauthorizedAccessError,Microsoft.PowerShell.Commands.NewItemCommand\t\t\t-2147024891\t\t\tx"),
            run(ErrorKind::AccessDenied)
        );
        assert_eq!(
            read("run\tConstrainedLanguage\r\nMethodInvocationNotSupportedInConstrainedLanguage\t\t\t-2146233087\t\t\tx"),
            run(ErrorKind::BlockedByPolicy)
        );
        assert_eq!(read("run\tFullLanguage\r\nCommandNotFoundException\t\t\t-2146233087\t\t\tx"), run(ErrorKind::MissingCommand));
        assert_eq!(read("run\tFullLanguage"), run(ErrorKind::Unknown));
        assert_eq!(read("run\tConstrainedLanguage\r\nConversionSupportedOnlyToCoreTypes\t\t\t-2146233087\t\t\tx"), run(ErrorKind::BlockedByPolicy));
        assert!(read_report("Access is denied.\r\n").is_none());
        let missing = "WebException\t\tProtocolError\t-2146233087\t-2146233079\t\tx";
        assert_eq!(read(&format!("run\tFullLanguage\r\n{WRITTEN}\r\n{missing}\r\nIOException\t\t\t-2146233087\t-2147024784\t\tx")), run(ErrorKind::DiskFull));
        assert_eq!(read(&format!("run\tFullLanguage\r\n{missing}\r\nWebException\t\tConnectionClosed\t0\t0\t\tx")), run(ErrorKind::ConnectionLost));
        assert_eq!(read(&format!("run\tFullLanguage\r\n{missing}")), run(ErrorKind::Refused));
        assert_eq!(report(&format!("run\tFullLanguage\r\n{WRITTEN}")).message.as_deref(), Some("Failed to get latest version: x"));
    }

    #[test]
    fn reads_each_clis_version_line() {
        assert_eq!(version_in("2.1.280 (Claude Code)").as_deref(), Some("2.1.280"));
        assert_eq!(version_in("codex-cli 0.156.1").as_deref(), Some("0.156.1"));
        assert_eq!(version_in("v0.0.10\n").as_deref(), Some("0.0.10"));
        assert_eq!(version_in("0.85.1").as_deref(), Some("0.85.1"));
        assert_eq!(version_in("no version here 1.2"), None);
    }

    #[test]
    fn compares_numerically_not_as_text() {
        assert!(newer("0.87.1", "0.85.1"));
        assert!(newer("2.1.280", "2.1.99"));
        assert!(!newer("0.0.10", "0.0.10"));
        assert!(!newer("2.1.267", "2.1.280"));
        assert!(!newer("garbage", "1.0.0"));
    }

    /// Asks the installed CLIs and the network. Run by hand when a vendor moves
    /// its version endpoint: `cargo test agent_updates -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn what_the_installed_agents_answer() {
        for check in check_agent_updates().await {
            match check.update {
                Some(u) => println!("{}: {} -> {}", u.label, u.current, u.latest),
                None => println!("{}: current", check.harness.label()),
            }
        }
    }
}
