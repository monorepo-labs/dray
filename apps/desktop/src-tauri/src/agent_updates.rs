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

use crate::binpath;
use crate::harness::{agent_path, Harness};
use serde::Serialize;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use ts_rs::TS;

const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// An updater downloads a whole binary or package, so it gets far longer than a
/// probe — but still a bound, or a CLI that decided to prompt would hold the
/// button spinning until the app restarted.
const UPDATE_TIMEOUT: Duration = Duration::from_secs(300);

/// The vendor's installer, run with no window: `/bin/sh` off Windows, and on it
/// the PowerShell `install.ps1` each vendor publishes for it, which Windows'
/// own PowerShell 5.1 runs.
#[cfg(not(windows))]
fn installer(script: &str) -> Command {
    let script = without_curl(script, has_tool("curl"), has_tool("wget"));
    let mut command = Command::new("/bin/sh");
    command.args(["-c", &script]).stdin(Stdio::null());
    command
}

#[cfg(not(windows))]
fn has_tool(name: &str) -> bool {
    ["/usr/bin", "/bin", "/usr/local/bin"].iter().any(|dir| std::path::Path::new(dir).join(name).is_file())
}

/// Whether curl has to be installed before this agent's installer can run:
/// pi's and OpenCode's fetch with curl inside, and the rest fall back to wget,
/// so they need it only where wget is missing too.
#[cfg(target_os = "linux")]
fn needs_curl(harness: Harness) -> bool {
    !has_tool("curl") && (matches!(harness, Harness::Pi | Harness::OpenCode) || !has_tool("wget"))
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

#[cfg(windows)]
fn installer(script: &str) -> Command {
    let mut command = Command::new("powershell");
    command
        // Interactive, on a pipe closed at once: a script that checks for a
        // terminal finds none and takes its defaults, and one that asks
        // anyway, as pi's does about PATH, reads an empty answer, its
        // default. NUL reads as a console to .NET, and -NonInteractive turns
        // that unguarded question into a failure after pi is installed.
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script])
        .stdin(Stdio::piped())
        .creation_flags(crate::platform::CREATE_NO_WINDOW);
    crate::platform::own_module_path(&mut command);
    command
}

/// A failed installer's reason: its newest line that says something. Colour
/// codes come out first, since OpenCode ends on a bare `ESC[0m`, and so does
/// PowerShell's error furniture (`At line:1`, `+ ~~~`, `+ CategoryInfo`),
/// which follows the one line naming what went wrong.
fn reason(text: &str) -> Option<String> {
    text.lines()
        .map(crate::title::readable)
        .filter(|line| !line.is_empty() && !line.starts_with('+') && !line.starts_with("At line:"))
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
    harness: Harness,
    label: String,
    current: String,
    latest: String,
}

/// One agent's answer. `update` is `None` where it is current or not installed.
#[derive(Serialize, TS)]
#[ts(export, export_to = "events.ts")]
pub struct AgentCheck {
    harness: Harness,
    update: Option<AgentUpdate>,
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
    let bin = binpath::agent_binary(harness).await;
    if !bin.is_absolute() {
        return Err(format!("{} is not installed", harness.label()));
    }
    let output = tokio::time::timeout(
        UPDATE_TIMEOUT,
        command(&bin).args(update_args(harness)).output(),
    )
    .await
    .map_err(|_| format!("{} update took too long", harness.label()))?
    .map_err(|err| format!("could not run {}: {err}", harness.label()))?;

    if !output.status.success() {
        // stderr last, since that is where the reason usually is.
        let text = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return Err(reason(&text).unwrap_or_else(|| format!("{} update failed", harness.label())));
    }
    // "Updated" is read back, never assumed, so a recheck that cannot answer
    // is a failure rather than the success its silence would look like.
    check(harness)
        .await
        .map_err(|()| format!("{} updated, but its new version could not be read", harness.label()))
}

/// The same updater, in Terminal, for when the in-app run failed and the reader
/// wants to watch it or answer something it asked.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn update_agent_in_terminal(harness: Harness) -> Result<(), String> {
    let bin = binpath::agent_binary(harness).await;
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
/// drops the cached miss so it reads as installed at once. `Err` carries the
/// installer's last line, which names the step that failed.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn install_agent(harness: Harness) -> Result<(), String> {
    let script = harness.install_command();
    if script.is_empty() {
        return Err(no_installer(harness));
    }
    if !binpath::agent_installed(harness).await {
        #[cfg(target_os = "linux")]
        if needs_curl(harness) {
            use crate::tool_install::{CANCELLED, NO_INSTALLER, NO_PRIVILEGE};
            crate::tool_install::install_curl().await.map_err(|err| match err.as_str() {
                // Sentinels pass through, so onboarding can hand the install
                // to a terminal or report why.
                CANCELLED | NO_INSTALLER | NO_PRIVILEGE => err,
                _ => format!("{} needs curl, and installing it failed: {err}", harness.label()),
            })?;
        }
        // pi's install.ps1 installs Node.js only when it can ask.
        #[cfg(windows)]
        if harness == Harness::Pi {
            crate::tool_install::ensure_node().await.map_err(|err| match err.as_str() {
                crate::tool_install::CANCELLED => err,
                _ => format!("pi needs Node.js, and installing it failed: {err}"),
            })?;
        }
        let output = tokio::time::timeout(
            UPDATE_TIMEOUT,
            installer(script).kill_on_drop(true).output(),
        )
        .await
        .map_err(|_| format!("{} install took too long", harness.label()))?
        .map_err(|err| format!("could not install {}: {err}", harness.label()))?;
        if !output.status.success() {
            let text = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            return Err(reason(&text).unwrap_or_else(|| format!("{} install failed", harness.label())));
        }
    }
    if recheck_agent(harness).await {
        Ok(())
    } else {
        Err(format!("{} installed, but Dray can't find it", harness.label()))
    }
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

fn update_args(harness: Harness) -> &'static [&'static str] {
    match harness {
        Harness::ClaudeCode => &["update"],
        Harness::Codex => &["update"],
        Harness::Pi => &["update", "--self"],
        Harness::Fx => &["upgrade"],
        Harness::Grok => &["update"],
        Harness::OpenCode => &["upgrade"],
        Harness::Antigravity => &["update"],
        Harness::Other(_) => &[],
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
    let latest = match harness {
        Harness::ClaudeCode => {
            get(&format!(
                "https://downloads.claude.ai/claude-code-releases/{}",
                claude_channel()
            ))
            .await?
        }
        Harness::Codex => json_version("https://registry.npmjs.org/@openai/codex/latest").await?,
        Harness::Pi => json_version("https://pi.dev/api/latest-version").await?,
        Harness::Fx => get("https://releases.fx.sh/latest.txt").await?,
        // `opencode-ai` is OpenCode 1 alone; 2 ships as `@opencode/cli`. Read
        // off the one running, so 2 is never told to "update" to 1.19.
        Harness::OpenCode if parse(&current).is_some_and(|(major, _, _)| major < 2) => {
            json_version("https://registry.npmjs.org/opencode-ai/latest").await?
        }
        Harness::OpenCode => json_version("https://registry.npmjs.org/@opencode/cli/latest").await?,
        // The manifest Google's own installer reads; every platform's names
        // the same version.
        Harness::Antigravity => {
            json_version("https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/linux_amd64.json")
                .await?
        }
        _ => return None,
    };
    Some((current, version_in(&latest)?))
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
fn newer(latest: &str, current: &str) -> bool {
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
        // TEMPORARY: take the runner's Node away so nodejs.org's MSI installs it.
        #[cfg(windows)]
        if harness == Harness::Pi && std::env::var_os("CI").is_some() {
            let script = concat!(
                "Get-CimInstance Win32_Product -Filter \"Name like 'Node.js%'\" | ForEach-Object { ",
                "Start-Process msiexec.exe -ArgumentList '/x',$_.IdentifyingNumber,'/qn','/norestart' -Wait };",
                "Remove-Item -Recurse -Force \"$env:ProgramFiles\\nodejs\" -ErrorAction SilentlyContinue;",
                "if (Test-Path \"$env:ProgramFiles\\nodejs\\node.exe\") { throw 'Node still installed' }",
            );
            let removed = std::process::Command::new("powershell").args(["-NoProfile", "-Command", script]).status().unwrap();
            assert!(removed.success(), "could not remove the runner's Node");
            println!("runner's Node removed");
        }
        let before = binpath::agent_installed(harness).await;
        let result = install_agent(harness).await;
        if !harness.runs_here() {
            let error = result.unwrap_err();
            assert!(error.contains("macOS and Linux only"), "{error}");
            println!("{name}: not offered here ({error})");
            return;
        }
        result.unwrap();
        let bin = binpath::agent_binary(harness).await;
        assert!(bin.is_absolute(), "{name} not found after install");
        let out = binpath::command(&bin).arg("--version").env("PATH", agent_path(&bin)).output().await.unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{name} --version: {said} {}", String::from_utf8_lossy(&out.stderr));
        println!("{name}: installed before: {before}; at {}; {}", bin.display(), said.trim());
        #[cfg(windows)]
        if harness == Harness::Pi {
            let node = std::path::PathBuf::from(std::env::var_os("ProgramFiles").unwrap()).join("nodejs").join("node.exe");
            let out = std::process::Command::new(&node).arg("--version").output().unwrap();
            println!("Node at {}: {}", node.display(), String::from_utf8_lossy(&out.stdout).trim());
        }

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
