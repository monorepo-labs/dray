//! Installs `gh` for onboarding, on each platform by the route GitHub
//! documents: Homebrew on a Mac, winget on Windows, and on Linux GitHub's own
//! apt or rpm repo, or the distro's package, behind a privilege prompt.
//!
//! The caller looks for `gh` again afterwards rather than trusting the exit
//! code: winget answers non-zero for a package it already has, and a package
//! manager can fail on an unrelated repo after putting `gh` in place.

#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

/// Answered when this machine has nothing Dray can install `gh` with. The
/// caller sends the reader to GitHub's page.
pub const NO_INSTALLER: &str = "no-installer";
/// Linux only: a root install with no way to ask for the password here
/// (no passwordless sudo, no polkit agent). The caller runs it in a terminal,
/// where sudo can ask.
pub const NO_PRIVILEGE: &str = "no-privilege";
/// The reader turned the privilege prompt down.
pub const CANCELLED: &str = "cancelled";

const TIMEOUT: Duration = Duration::from_secs(600);

/// Runs the installer here, without a window. `Ok` means it ran, not that
/// `gh` is now found.
pub async fn install() -> Result<(), String> {
    let (mut command, pkexec) = installer().await?;
    let output = tokio::time::timeout(TIMEOUT, command.stdin(Stdio::null()).kill_on_drop(true).output())
        .await
        .map_err(|_| "GitHub CLI install took too long".to_string())?
        .map_err(|err| format!("could not run the GitHub CLI installer: {err}"))?;
    if output.status.success() {
        return Ok(());
    }
    // pkexec's own codes: 126 is the dialog dismissed, 127 no agent to ask
    // with, or not allowed.
    if pkexec {
        match output.status.code() {
            Some(126) => return Err(CANCELLED.into()),
            Some(127) => return Err(NO_PRIVILEGE.into()),
            _ => {}
        }
    }
    let text = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let said = text.lines().map(str::trim).filter(|line| !line.is_empty()).last();
    Err(said.unwrap_or("GitHub CLI install failed").to_string())
}

/// The same install as one line for a terminal, for when the in-app run
/// failed or could not ask for the password. `None` where there is nothing
/// to run.
#[cfg(target_os = "linux")]
pub fn terminal_line() -> Option<String> {
    if let Some(brew) = linuxbrew() {
        return Some(format!("{} install gh", crate::apps::sh_quote(&brew.to_string_lossy())));
    }
    linux_script().map(|script| format!("sudo sh -c {}", crate::apps::sh_quote(&script)))
}

/// [`terminal_line`] on Windows: a PowerShell line, where winget can show
/// its progress and the UAC prompt sits in front of the reader.
#[cfg(windows)]
pub fn terminal_line() -> Option<String> {
    Some(format!("winget install {}", WINGET_ARGS.join(" ")))
}

#[cfg(target_os = "macos")]
pub fn terminal_line() -> Option<String> {
    brew().map(|brew| format!("{} install gh", crate::apps::sh_quote(&brew.to_string_lossy())))
}

/// The installer, and whether it is pkexec, whose exit codes mean something
/// of their own.
#[cfg(target_os = "macos")]
async fn installer() -> Result<(Command, bool), String> {
    // The Mac keeps its own sentinel: onboarding sends a Mac with no
    // Homebrew to GitHub's page, which offers the .pkg.
    let brew = brew().ok_or("no-brew")?;
    Ok((brew_install(&brew), false))
}

#[cfg(target_os = "macos")]
fn brew() -> Option<PathBuf> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"].into_iter().map(PathBuf::from).find(|p| p.exists())
}

#[cfg(unix)]
fn brew_install(brew: &Path) -> Command {
    let mut command = Command::new(brew);
    // Its own update first can take minutes and changes nothing gh needs.
    command.args(["install", "gh"]).env("HOMEBREW_NO_AUTO_UPDATE", "1");
    command
}

/// `--silent` still lets the MSI raise UAC, which is the prompt the machine-wide
/// install needs; the agreements are accepted up front since nothing can
/// answer winget's own questions.
#[cfg(windows)]
const WINGET_ARGS: [&str; 7] = [
    "--id",
    "GitHub.cli",
    "--exact",
    "--source",
    "winget",
    "--accept-package-agreements",
    "--accept-source-agreements",
];

#[cfg(windows)]
async fn installer() -> Result<(Command, bool), String> {
    if let Some(winget) = winget() {
        let mut command = Command::new(winget);
        command
            .arg("install")
            .args(WINGET_ARGS)
            .args(["--silent", "--disable-interactivity"])
            .creation_flags(crate::platform::CREATE_NO_WINDOW);
        return Ok((command, false));
    }
    // Scoop is a PowerShell script behind a shim, and installs per user.
    let scoop = std::env::home_dir().map(|h| h.join("scoop").join("shims").join("scoop.ps1")).filter(|p| p.is_file());
    if let Some(scoop) = scoop {
        let mut command = Command::new("powershell");
        command
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(scoop)
            .args(["install", "gh"])
            .creation_flags(crate::platform::CREATE_NO_WINDOW);
        return Ok((command, false));
    }
    Err(NO_INSTALLER.into())
}

/// `winget.exe` on `PATH`, else where Windows keeps its app alias: a `PATH`
/// inherited from before the App Installer arrived can lack it.
#[cfg(windows)]
fn winget() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).map(|dir| dir.join("winget.exe")).collect::<Vec<_>>())
        .unwrap_or_default();
    let alias = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Microsoft").join("WindowsApps").join("winget.exe"));
    on_path.into_iter().chain(alias).find(|p| p.is_file())
}

#[cfg(target_os = "linux")]
async fn installer() -> Result<(Command, bool), String> {
    // Linuxbrew needs no root, so it goes first where the reader has it.
    if let Some(brew) = linuxbrew() {
        return Ok((brew_install(&brew), false));
    }
    let script = linux_script().ok_or(NO_INSTALLER)?;
    // SAFETY: geteuid has no preconditions and cannot fail.
    if unsafe { libc::geteuid() } == 0 {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", &script]);
        return Ok((command, false));
    }
    // Passwordless sudo is consent the reader already gave; asking again
    // would be a prompt for nothing.
    if let Some(sudo) = system_tool("sudo") {
        let ok = Command::new(&sudo)
            .args(["-n", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
        if ok.is_ok_and(|s| s.success()) {
            let mut command = Command::new(sudo);
            command.args(["-n", "/bin/sh", "-c", &script]);
            return Ok((command, false));
        }
    }
    let graphical = std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some();
    if let Some(pkexec) = system_tool("pkexec").filter(|_| graphical) {
        let mut command = Command::new(pkexec);
        command.args(["/bin/sh", "-c", &script]);
        return Ok((command, true));
    }
    Err(NO_PRIVILEGE.into())
}

#[cfg(target_os = "linux")]
fn linuxbrew() -> Option<PathBuf> {
    let home = std::env::home_dir();
    [Some(PathBuf::from("/home/linuxbrew/.linuxbrew/bin/brew")), home.map(|h| h.join(".linuxbrew/bin/brew"))]
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
}

/// A system binary by its usual paths, never the inherited `PATH`, which an
/// AppImage fronts with its own `usr/bin`.
#[cfg(target_os = "linux")]
fn system_tool(name: &str) -> Option<PathBuf> {
    ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].into_iter().map(|dir| Path::new(dir).join(name)).find(|p| p.is_file())
}

#[cfg(target_os = "linux")]
fn linux_script() -> Option<String> {
    script_for(|name| system_tool(name).is_some())
}

/// The root script for whichever package manager `has` finds: GitHub's own
/// repo where it publishes one (apt, dnf/yum, zypper), so the reader gets a
/// current `gh` rather than the one their release froze, and the distro's
/// package on Arch and Alpine, whose own is current. On apt and dnf a repo
/// that cannot be fetched falls back to the distro's package.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn script_for(has: impl Fn(&str) -> bool) -> Option<String> {
    // Fresh Ubuntu desktops ship wget and no curl.
    const FETCH: &str = "fetch() { if command -v curl >/dev/null 2>&1; then curl -fsSL \"$1\"; else wget -qO- \"$1\"; fi; }";
    let body = if has("apt-get") {
        "export DEBIAN_FRONTEND=noninteractive
k=/etc/apt/keyrings/githubcli-archive-keyring.gpg
mkdir -p -m 755 /etc/apt/keyrings
if fetch https://cli.github.com/packages/githubcli-archive-keyring.gpg > \"$k.tmp\"; then
  mv \"$k.tmp\" \"$k\" && chmod go+r \"$k\"
  echo \"deb [arch=$(dpkg --print-architecture) signed-by=$k] https://cli.github.com/packages stable main\" > /etc/apt/sources.list.d/github-cli.list
else
  rm -f \"$k.tmp\"
fi
apt-get update || true
apt-get install -y gh"
            .to_string()
    } else if has("dnf") || has("yum") {
        let pm = if has("dnf") { "dnf" } else { "yum" };
        format!("r=/etc/yum.repos.d/gh-cli.repo\nfetch https://cli.github.com/packages/rpm/gh-cli.repo > \"$r\" || rm -f \"$r\"\n{pm} install -y gh")
    } else if has("zypper") {
        "zypper --non-interactive addrepo https://cli.github.com/packages/rpm/gh-cli.repo || true
zypper --non-interactive --gpg-auto-import-keys install gh"
            .to_string()
    } else if has("pacman") {
        "pacman -S --noconfirm --needed github-cli".to_string()
    } else if has("apk") {
        "apk add github-cli".to_string()
    } else {
        return None;
    };
    Some(format!("set -e\n{FETCH}\n{body}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each package manager gets its own route, apt and dnf by GitHub's repo,
    /// and a machine with none gets nothing to run rather than a guess.
    #[test]
    fn picks_a_route_per_package_manager() {
        let only = |name: &'static str| move |n: &str| n == name;
        let apt = script_for(only("apt-get")).unwrap();
        assert!(apt.contains("https://cli.github.com/packages stable main"));
        assert!(apt.ends_with("apt-get install -y gh"));
        assert!(script_for(only("dnf")).unwrap().ends_with("dnf install -y gh"));
        assert!(script_for(only("yum")).unwrap().ends_with("yum install -y gh"));
        assert!(script_for(only("zypper")).unwrap().contains("gh-cli.repo"));
        assert!(script_for(only("pacman")).unwrap().contains("github-cli"));
        assert!(script_for(only("apk")).unwrap().contains("apk add github-cli"));
        assert_eq!(script_for(|_| false), None);
    }

    /// The real install on a machine with no `gh`, then the same process
    /// finding it: what onboarding's card relies on. Run by
    /// `onboarding-windows.yml` on a runner whose `gh` it removed first.
    #[tokio::test]
    #[ignore = "installs gh for real"]
    async fn live_install_is_found_without_a_restart() {
        assert_eq!(crate::binpath::gh().await, None, "gh must be missing first");
        assert_eq!(crate::github::install_gh().await, Ok(true));
        let gh = crate::binpath::gh().await.expect("found in this same process");
        let out = std::process::Command::new(&gh).arg("--version").output().unwrap();
        assert!(out.status.success());
        println!("gh found at {}: {}", gh.display(), String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or(""));
    }

    /// Every route is valid sh, since a syntax error would read as the
    /// install failing for no reason the reader could act on.
    #[cfg(unix)]
    #[test]
    fn every_script_parses() {
        for pm in ["apt-get", "dnf", "yum", "zypper", "pacman", "apk"] {
            let script = script_for(|n| n == pm).unwrap();
            let status = std::process::Command::new("/bin/sh").args(["-n", "-c", &script]).status().unwrap();
            assert!(status.success(), "{pm}: {script}");
        }
    }
}
