//! Installs the system tools onboarding needs and a fresh machine lacks, each
//! by the route its maker documents: `gh` (Homebrew on a Mac, winget on
//! Windows, GitHub's own apt or rpm repo or the distro's package on Linux),
//! Git for Windows (winget), which Claude Code needs there, and curl on a
//! Linux that has none, which pi's and OpenCode's installers need. A Windows
//! with no winget gets Git and `gh` from their own latest GitHub release,
//! and Node.js, which pi needs there, from nodejs.org.
//!
//! Callers look for the tool again afterwards rather than trusting the exit
//! code: winget answers non-zero for a package it already has, and a package
//! manager can fail on an unrelated repo after putting the tool in place.

#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

/// Answered when this machine has nothing Dray can install with. The caller
/// sends the reader to the tool's page.
pub const NO_INSTALLER: &str = "no-installer";
/// Linux only: a root install with no way to ask for the password here (no
/// passwordless sudo, no polkit agent). The caller runs it in a terminal,
/// where sudo can ask.
pub const NO_PRIVILEGE: &str = "no-privilege";
/// The reader turned the privilege prompt down.
pub const CANCELLED: &str = "cancelled";

const TIMEOUT: Duration = Duration::from_secs(600);

static INSTALLS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One install at a time, tools and agents alike, in the order asked. Each
/// downloads tens to hundreds of megabytes, and onboarding let a reader start
/// four agents and gh at once on a line that could carry none of them inside
/// its timeout (#2185). Taken by each entry point; `ensure_node` and
/// `install_curl` run inside an agent install that already holds it.
pub async fn one_at_a_time() -> tokio::sync::MutexGuard<'static, ()> {
    INSTALLS.lock().await
}

/// Installs `gh` here, without a window. `Ok` means the installer ran, not
/// that `gh` is now found.
pub async fn install_gh() -> Result<(), String> {
    let _turn = one_at_a_time().await;
    #[cfg(windows)]
    if winget().is_none() && scoop().is_none() {
        return install_from_release("cli/cli", "GitHub CLI", gh_asset, "gh.msi", gh_msi).await;
    }
    let (command, pkexec) = gh_installer().await?;
    run(command, pkexec, "GitHub CLI").await
}

/// Runs one installer to its end, its failure reduced to a sentinel or its
/// own last line.
async fn run(mut command: Command, pkexec: bool, what: &str) -> Result<(), String> {
    let output = tokio::time::timeout(TIMEOUT, command.stdin(Stdio::null()).kill_on_drop(true).output())
        .await
        .map_err(|_| format!("{what} install took too long"))?
        .map_err(|err| format!("could not run the {what} installer: {err}"))?;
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
    Err(said.map_or_else(|| format!("{what} install failed"), String::from))
}

/// The `gh` install as one line for a terminal, for when the in-app run
/// failed or could not ask for the password. `None` where there is nothing
/// to run.
#[cfg(target_os = "linux")]
pub fn gh_terminal_line() -> Option<String> {
    if let Some(brew) = linuxbrew() {
        return Some(format!("{} install gh", crate::apps::sh_quote(&brew.to_string_lossy())));
    }
    gh_script(&system_has).map(|script| format!("sudo sh -c {}", crate::apps::sh_quote(&script)))
}

/// [`gh_terminal_line`] on Windows: a PowerShell line, where winget shows its
/// progress and the UAC prompt sits in front of the reader. `None` with no
/// winget, so the reader gets GitHub's page rather than a line that fails.
#[cfg(windows)]
pub fn gh_terminal_line() -> Option<String> {
    winget().map(|_| format!("winget install {}", winget_args("GitHub.cli").join(" ")))
}

#[cfg(target_os = "macos")]
pub fn gh_terminal_line() -> Option<String> {
    brew().map(|brew| format!("{} install gh", crate::apps::sh_quote(&brew.to_string_lossy())))
}

/// The installer, and whether it is pkexec, whose exit codes mean something
/// of their own.
#[cfg(target_os = "macos")]
async fn gh_installer() -> Result<(Command, bool), String> {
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

/// winget's arguments for `id`. The agreements are accepted up front since
/// nothing can answer winget's own questions; a machine-wide package still
/// raises UAC, which is the prompt it needs.
#[cfg(windows)]
fn winget_args(id: &str) -> [&str; 7] {
    ["--id", id, "--exact", "--source", "winget", "--accept-package-agreements", "--accept-source-agreements"]
}

#[cfg(windows)]
fn winget_install(winget: PathBuf, id: &str) -> Command {
    let mut command = Command::new(winget);
    command
        .arg("install")
        .args(winget_args(id))
        .args(["--silent", "--disable-interactivity"])
        .creation_flags(crate::platform::CREATE_NO_WINDOW);
    command
}

#[cfg(windows)]
async fn gh_installer() -> Result<(Command, bool), String> {
    if let Some(winget) = winget() {
        return Ok((winget_install(winget, "GitHub.cli"), false));
    }
    if let Some(scoop) = scoop() {
        let mut command = Command::new("powershell");
        command
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(scoop)
            .args(["install", "gh"])
            .creation_flags(crate::platform::CREATE_NO_WINDOW);
        crate::platform::own_module_path(&mut command);
        return Ok((command, false));
    }
    Err(NO_INSTALLER.into())
}

/// Scoop is a PowerShell script behind a shim, and installs per user.
#[cfg(windows)]
fn scoop() -> Option<PathBuf> {
    std::env::home_dir().map(|h| h.join("scoop").join("shims").join("scoop.ps1")).filter(|p| p.is_file())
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

/// Makes sure Git for Windows is here, installing it with winget where it is
/// not, or from its own release where winget is missing, and puts its `cmd`
/// folder on this process's `PATH` so Dray's own `git` calls find it without
/// a restart. Claude Code needs its Git Bash; an agent's children get its
/// folders from [`crate::binpath`]'s known dirs.
/// `Ok(true)` where it installed Git just now.
#[cfg(windows)]
pub async fn ensure_git() -> Result<bool, String> {
    if let Some(root) = crate::binpath::git_for_windows() {
        adopt_git(&root);
        return Ok(false);
    }
    let _turn = one_at_a_time().await;
    // An install of Git ahead in the queue answers this one.
    if let Some(root) = crate::binpath::git_for_windows() {
        adopt_git(&root);
        return Ok(false);
    }
    let ran = match winget() {
        Some(winget) => run(winget_install(winget, "Git.Git"), false, "Git").await,
        None => install_from_release("git-for-windows/git", "Git", git_asset, "git-setup.exe", git_setup).await,
    };
    match crate::binpath::git_for_windows() {
        Some(root) => {
            adopt_git(&root);
            Ok(true)
        }
        None => ran.and(Err("Git installed, but Dray can't find it".into())),
    }
}

/// Git for Windows is Windows' alone.
#[cfg(not(windows))]
pub async fn ensure_git() -> Result<bool, String> {
    Ok(false)
}

/// Puts `<root>\cmd` at the front of this process's `PATH`, where every bare
/// `Command::new("git")` here looks.
#[cfg(windows)]
fn adopt_git(root: &std::path::Path) {
    put_first_on_path(root.join("cmd"));
}

/// `dir` at the front of this process's `PATH`, for its children to find a
/// tool installed since it started. Safe on Windows, where std takes its own
/// lock around every environment read and write.
#[cfg(windows)]
fn put_first_on_path(dir: PathBuf) {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    // Moved, not skipped, when already listed: an older copy earlier on PATH
    // would otherwise still win.
    dirs.retain(|d| d != &dir);
    dirs.insert(0, dir);
    if let Ok(joined) = std::env::join_paths(dirs) {
        std::env::set_var("PATH", joined);
    }
}

/// One asset of a GitHub release, as its API lists it. `digest` is
/// `sha256:<hex>`, published for every asset GitHub hosts.
#[derive(serde::Deserialize)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(serde::Deserialize)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Release {
    assets: Vec<Asset>,
}

/// The Git for Windows installer for this CPU: never PortableGit or MinGit,
/// which ship beside it.
#[cfg_attr(not(windows), allow(dead_code))]
fn git_asset<'a>(assets: &'a [Asset], arch: &str) -> Option<&'a Asset> {
    let suffix = match arch {
        "x86_64" => "-64-bit.exe",
        "aarch64" => "-arm64.exe",
        _ => return None,
    };
    assets.iter().find(|a| a.name.starts_with("Git-") && a.name.ends_with(suffix))
}

/// gh's MSI for this CPU.
#[cfg_attr(not(windows), allow(dead_code))]
fn gh_asset<'a>(assets: &'a [Asset], arch: &str) -> Option<&'a Asset> {
    let suffix = match arch {
        "x86_64" => "_windows_amd64.msi",
        "aarch64" => "_windows_arm64.msi",
        "x86" => "_windows_386.msi",
        _ => return None,
    };
    assets.iter().find(|a| a.name.starts_with("gh_") && a.name.ends_with(suffix))
}

/// One release in nodejs.org's `index.json`. `lts` is `false`, or the line's
/// codename.
#[derive(serde::Deserialize)]
#[cfg_attr(not(windows), allow(dead_code))]
struct NodeRelease {
    version: String,
    #[serde(default)]
    lts: serde_json::Value,
}

/// The newest LTS version, as `v24.12.0`. The index lists newest first.
#[cfg_attr(not(windows), allow(dead_code))]
fn node_lts(index: &[NodeRelease]) -> Option<&str> {
    index.iter().find(|r| r.lts.is_string()).map(|r| r.version.as_str())
}

/// Node's MSI name for `version` on this CPU.
#[cfg_attr(not(windows), allow(dead_code))]
fn node_msi_name(version: &str, arch: &str) -> Option<String> {
    let cpu = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(format!("node-{version}-{cpu}.msi"))
}

/// `name`'s hash in a `SHASUMS256.txt`: one `<hex>  <name>` per line.
#[cfg_attr(not(windows), allow(dead_code))]
fn sha256_listed<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim() == name && hash.len() == 64).then_some(hash)
    })
}

/// Git's Inno Setup run silently. It installs for every user and raises UAC
/// itself where it needs to, as winget's does: it ignores `/CURRENTUSER`.
#[cfg(windows)]
fn git_setup(exe: &std::path::Path) -> Command {
    let mut command = Command::new(exe);
    command
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCANCEL", "/SP-"])
        .creation_flags(crate::platform::CREATE_NO_WINDOW);
    command
}

/// gh's MSI with no UI, for this user alone so nothing needs elevating: it
/// lands in `%LOCALAPPDATA%\Programs\GitHub CLI`.
#[cfg(windows)]
fn gh_msi(msi: &std::path::Path) -> Command {
    let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut command = Command::new(system.join("System32").join("msiexec.exe"));
    command
        .arg("/i")
        .arg(msi)
        .args(["/qn", "/norestart", "ALLUSERS=2", "MSIINSTALLPERUSER=1"])
        .creation_flags(crate::platform::CREATE_NO_WINDOW);
    command
}

/// Node.js's MSI, run with no UI by an elevated msiexec: it installs only for
/// every user, so it needs the UAC prompt winget's Node package raises too.
/// A prompt turned down answers [`CANCELLED`].
#[cfg(windows)]
fn node_msi(msi: &std::path::Path) -> Command {
    let mut command = Command::new("powershell");
    command
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command"])
        .arg(concat!(
            "try{$p=Start-Process msiexec.exe -ArgumentList '/i',('\"'+$env:DRAY_MSI+'\"'),'/qn','/norestart' -Verb RunAs -Wait -PassThru}",
            "catch{Write-Output 'cancelled';exit 1};",
            "if($p.ExitCode -notin 0,3010){Write-Output \"Node.js installer exited $($p.ExitCode)\";exit 1}",
        ))
        .env("DRAY_MSI", msi)
        .creation_flags(crate::platform::CREATE_NO_WINDOW);
    crate::platform::own_module_path(&mut command);
    command
}

/// An installer to fetch: where, its size, and the sha256 its maker publishes.
#[cfg(windows)]
struct Download {
    url: String,
    size: u64,
    sha256: String,
}

/// Installs `what` from the latest release of GitHub's `repo`, for a Windows
/// with no winget: the installer `pick` names for this CPU, then run by
/// `command`.
#[cfg(windows)]
async fn install_from_release(
    repo: &str,
    what: &str,
    pick: for<'a> fn(&'a [Asset], &str) -> Option<&'a Asset>,
    file_name: &str,
    command: fn(&std::path::Path) -> Command,
) -> Result<(), String> {
    let download = release_download(repo, what, pick).await?;
    install_downloaded(what, download, file_name, command).await
}

/// The asset `pick` names in `repo`'s latest release, with the sha256 GitHub
/// publishes for it.
#[cfg(windows)]
async fn release_download(
    repo: &str,
    what: &str,
    pick: for<'a> fn(&'a [Asset], &str) -> Option<&'a Asset>,
) -> Result<Download, String> {
    let lookup = async {
        crate::http()
            .get(format!("https://api.github.com/repos/{repo}/releases/latest"))
            .header("Accept", "application/vnd.github+json")
            .timeout(Duration::from_secs(30))
            .send()
            .await?
            .error_for_status()?
            .json::<Release>()
            .await
    };
    let release = lookup.await.map_err(|err| format!("could not look up the {what} installer: {err}"))?;
    let asset = pick(&release.assets, std::env::consts::ARCH).ok_or_else(|| format!("no {what} installer for this PC"))?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or_else(|| format!("the {what} installer has no published checksum"))?;
    Ok(Download { url: asset.browser_download_url.clone(), size: asset.size, sha256: sha256.to_string() })
}

/// Node.js's newest LTS MSI for this CPU off nodejs.org's own index, its
/// sha256 from that release's `SHASUMS256.txt` and its size from a HEAD.
#[cfg(windows)]
async fn node_download() -> Result<Download, String> {
    const DIST: &str = "https://nodejs.org/dist";
    let failed = |err: reqwest::Error| format!("could not look up the Node.js installer: {err}");
    let get = |url: String| crate::http().get(url).timeout(Duration::from_secs(30));
    let index: Vec<NodeRelease> =
        get(format!("{DIST}/index.json")).send().await.and_then(|r| r.error_for_status()).map_err(failed)?.json().await.map_err(failed)?;
    let version = node_lts(&index).ok_or("no Node.js LTS release listed")?;
    let name = node_msi_name(version, std::env::consts::ARCH).ok_or("no Node.js installer for this PC")?;
    let sums = get(format!("{DIST}/{version}/SHASUMS256.txt"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(failed)?
        .text()
        .await
        .map_err(failed)?;
    let sha256 = sha256_listed(&sums, &name).ok_or("the Node.js installer has no published checksum")?.to_string();
    let url = format!("{DIST}/{version}/{name}");
    let head = crate::http().head(&url).timeout(Duration::from_secs(30)).send().await.and_then(|r| r.error_for_status()).map_err(failed)?;
    let size = head
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse().ok())
        .ok_or("the Node.js installer's size is unknown")?;
    Ok(Download { url, size, sha256 })
}

/// Fetches `download` into a fresh folder under `file_name`, refusing it
/// unless size and sha256 match, runs `command` on it, and clears it away.
#[cfg(windows)]
async fn install_downloaded(
    what: &str,
    download: Download,
    file_name: &str,
    command: fn(&std::path::Path) -> Command,
) -> Result<(), String> {
    // A fixed name, not the listing's: that is text from the network.
    let dir = std::env::temp_dir().join(format!("dray-install-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| format!("could not download the {what} installer: {err}"))?;
    let file = dir.join(file_name);
    let fetched = crate::download::download_verified(&download.url, &file, download.size, &download.sha256, || false, |_| {});
    let result = match tokio::time::timeout(TIMEOUT, fetched).await {
        Ok(Ok(())) => run(command(&file), false, what).await,
        Ok(Err(err)) => Err(format!("could not download the {what} installer: {err:#}")),
        Err(_) => Err(format!("{what} install took too long")),
    };
    let _ = tokio::fs::remove_dir_all(&dir).await;
    result
}

/// Makes sure a Node.js pi can install on is here: the one on `PATH` where it
/// is 22.19 or newer, else Node's LTS by winget, or by its MSI from nodejs.org
/// with no winget, its folder then put on this process's `PATH` for the
/// installer to find. pi's `install.ps1` installs Node itself only when it can
/// ask.
#[cfg(windows)]
pub async fn ensure_node() -> Result<(), String> {
    if node_new_enough().await {
        return Ok(());
    }
    let ran = match winget() {
        Some(winget) => run(winget_install(winget, "OpenJS.NodeJS.LTS"), false, "Node.js").await,
        None => match node_download().await {
            Ok(download) => install_downloaded("Node.js", download, "node.msi", node_msi).await,
            Err(err) => Err(err),
        },
    };
    if let Some(dir) = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("nodejs")) {
        if dir.join("node.exe").is_file() {
            put_first_on_path(dir);
        }
    }
    if node_new_enough().await {
        return Ok(());
    }
    ran.and(Err("Node.js installed, but Dray can't find it".into()))
}

#[cfg(windows)]
async fn node_new_enough() -> bool {
    let mut command = Command::new("node");
    command.arg("--version").stdin(Stdio::null()).creation_flags(crate::platform::CREATE_NO_WINDOW);
    match tokio::time::timeout(Duration::from_secs(10), command.output()).await {
        Ok(Ok(out)) if out.status.success() => node_fits_pi(&String::from_utf8_lossy(&out.stdout)),
        _ => false,
    }
}

/// Whether `node --version`'s answer is 22.19 or newer, pi's floor.
#[cfg(any(windows, test))]
fn node_fits_pi(version: &str) -> bool {
    let mut parts = version.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(major), Some(minor)) => (major, minor) >= (22, 19),
        _ => false,
    }
}

#[cfg(target_os = "linux")]
async fn gh_installer() -> Result<(Command, bool), String> {
    // Linuxbrew needs no root, so it goes first where the reader has it.
    if let Some(brew) = linuxbrew() {
        return Ok((brew_install(&brew), false));
    }
    as_root(gh_script(&system_has).ok_or(NO_INSTALLER)?).await
}

/// Installs curl, for an agent installer that fetches with it inside: pi's
/// and OpenCode's. Fresh Ubuntu desktops ship wget and no curl.
#[cfg(target_os = "linux")]
pub async fn install_curl() -> Result<(), String> {
    let (command, pkexec) = as_root(package_script("curl", &system_has).ok_or(NO_INSTALLER)?).await?;
    run(command, pkexec, "curl").await
}

/// The curl install as a terminal line's first half, joined to what needs it
/// with `&&`.
#[cfg(target_os = "linux")]
pub fn curl_terminal_line() -> Option<String> {
    package_script("curl", &system_has).map(|script| format!("sudo sh -c {}", crate::apps::sh_quote(&script)))
}

/// `script` run as root: directly as root, by passwordless sudo, which is
/// consent the reader already gave, or by pkexec's dialog in a graphical
/// session. The flag says it is pkexec.
#[cfg(target_os = "linux")]
async fn as_root(script: String) -> Result<(Command, bool), String> {
    // SAFETY: geteuid has no preconditions and cannot fail.
    if unsafe { libc::geteuid() } == 0 {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", &script]);
        return Ok((command, false));
    }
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
fn system_has(name: &str) -> bool {
    system_tool(name).is_some()
}

/// The root script installing the distro's own `package` with whichever
/// package manager `has` finds. apt tries before refreshing its lists, since
/// a fresh install's lists are usually current and the refresh is slow.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn package_script(package: &str, has: &dyn Fn(&str) -> bool) -> Option<String> {
    Some(if has("apt-get") {
        format!(
            "export DEBIAN_FRONTEND=noninteractive\napt-get install -y {package} || {{ apt-get update || true; apt-get install -y {package}; }}"
        )
    } else if has("dnf") {
        format!("dnf install -y {package}")
    } else if has("yum") {
        format!("yum install -y {package}")
    } else if has("zypper") {
        format!("zypper --non-interactive install {package}")
    } else if has("pacman") {
        format!("pacman -S --noconfirm --needed {package}")
    } else if has("apk") {
        format!("apk add {package}")
    } else {
        return None;
    })
}

/// The root script installing `gh`: GitHub's own repo where it publishes one
/// (apt, dnf/yum, zypper), so the reader gets a current `gh` rather than the
/// one their release froze, and the distro's package on Arch and Alpine,
/// whose own is current. On apt and dnf a repo that cannot be fetched falls
/// back to the distro's package.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn gh_script(has: &dyn Fn(&str) -> bool) -> Option<String> {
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
    } else {
        return package_script("github-cli", has);
    };
    Some(format!("set -e\n{FETCH}\n{body}"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const MANAGERS: [&str; 6] = ["apt-get", "dnf", "yum", "zypper", "pacman", "apk"];

    /// Each package manager gets its own route, apt and dnf by GitHub's repo,
    /// and a machine with none gets nothing to run rather than a guess.
    #[test]
    fn node_fits_pi_from_22_19() {
        assert!(node_fits_pi("v22.19.0\r\n"));
        assert!(node_fits_pi("v24.1.0"));
        assert!(!node_fits_pi("v22.18.1"));
        assert!(!node_fits_pi("v20.19.0"));
        assert!(!node_fits_pi(""));
    }

    /// The installer for this CPU out of each release's real asset names,
    /// never the portable builds or another CPU's.
    #[test]
    fn release_assets_pick_the_installer_for_this_cpu() {
        let release = |names: &[&str]| -> Vec<Asset> {
            names
                .iter()
                .map(|name| Asset { name: name.to_string(), browser_download_url: String::new(), size: 0, digest: None })
                .collect()
        };
        let git = release(&[
            "Git-2.52.0-32-bit.tar.bz2",
            "Git-2.52.0-64-bit.tar.bz2",
            "MinGit-2.52.0-64-bit.zip",
            "PortableGit-2.52.0-64-bit.7z.exe",
            "PortableGit-2.52.0-arm64.7z.exe",
            "Git-2.52.0-arm64.exe",
            "Git-2.52.0-64-bit.exe",
        ]);
        let name = |a: Option<&Asset>| a.map(|a| a.name.clone());
        assert_eq!(name(git_asset(&git, "x86_64")).as_deref(), Some("Git-2.52.0-64-bit.exe"));
        assert_eq!(name(git_asset(&git, "aarch64")).as_deref(), Some("Git-2.52.0-arm64.exe"));
        assert_eq!(name(git_asset(&git, "x86")), None);
        let gh = release(&[
            "gh_2.83.0_checksums.txt",
            "gh_2.83.0_windows_386.zip",
            "gh_2.83.0_windows_amd64.zip",
            "gh_2.83.0_windows_arm64.msi",
            "gh_2.83.0_windows_amd64.msi",
            "gh_2.83.0_linux_amd64.deb",
        ]);
        assert_eq!(name(gh_asset(&gh, "x86_64")).as_deref(), Some("gh_2.83.0_windows_amd64.msi"));
        assert_eq!(name(gh_asset(&gh, "aarch64")).as_deref(), Some("gh_2.83.0_windows_arm64.msi"));
        assert_eq!(name(gh_asset(&gh, "x86")), None);
    }

    /// Node's newest LTS out of nodejs.org's index, its MSI for this CPU, and
    /// that file's line in the release's `SHASUMS256.txt`, never a near name.
    #[test]
    fn node_lts_msi_and_its_checksum() {
        let index: Vec<NodeRelease> = serde_json::from_str(
            r#"[{"version":"v25.2.1","lts":false,"files":["win-x64-msi"]},
                {"version":"v24.12.0","lts":"Krypton"},
                {"version":"v22.21.1","lts":"Jod"}]"#,
        )
        .unwrap();
        assert_eq!(node_lts(&index), Some("v24.12.0"));
        assert_eq!(node_lts(&index[..1]), None);
        assert_eq!(node_msi_name("v24.12.0", "x86_64").as_deref(), Some("node-v24.12.0-x64.msi"));
        assert_eq!(node_msi_name("v24.12.0", "aarch64").as_deref(), Some("node-v24.12.0-arm64.msi"));
        assert_eq!(node_msi_name("v24.12.0", "x86"), None);
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let sums = format!("{a}  node-v24.12.0-x64.msi.sig\n{b}  node-v24.12.0-x64.msi\n");
        assert_eq!(sha256_listed(&sums, "node-v24.12.0-x64.msi"), Some(b.as_str()));
        assert_eq!(sha256_listed(&sums, "node-v24.12.0-arm64.msi"), None);
    }

    #[test]
    fn gh_has_a_route_per_package_manager() {
        let gh = |name: &'static str| gh_script(&move |n: &str| n == name);
        let apt = gh("apt-get").unwrap();
        assert!(apt.contains("https://cli.github.com/packages stable main"));
        assert!(apt.ends_with("apt-get install -y gh"));
        assert!(gh("dnf").unwrap().ends_with("dnf install -y gh"));
        assert!(gh("yum").unwrap().ends_with("yum install -y gh"));
        assert!(gh("zypper").unwrap().contains("gh-cli.repo"));
        assert_eq!(gh("pacman").unwrap(), "pacman -S --noconfirm --needed github-cli");
        assert_eq!(gh("apk").unwrap(), "apk add github-cli");
        assert_eq!(gh_script(&|_| false), None);
    }

    #[test]
    fn curl_has_a_route_per_package_manager() {
        for pm in MANAGERS {
            let script = package_script("curl", &|n| n == pm).unwrap();
            assert!(script.contains(pm.trim_end_matches("-get")) && script.contains("curl"), "{pm}: {script}");
        }
        assert_eq!(package_script("curl", &|_| false), None);
    }

    /// Every route is valid sh, since a syntax error would read as the
    /// install failing for no reason the reader could act on.
    #[cfg(unix)]
    #[test]
    fn every_script_parses() {
        for pm in MANAGERS {
            let has = |n: &str| n == pm;
            for script in [gh_script(&has).unwrap(), package_script("curl", &has).unwrap()] {
                let status = std::process::Command::new("/bin/sh").args(["-n", "-c", &script]).status().unwrap();
                assert!(status.success(), "{pm}: {script}");
            }
        }
    }

    /// Temporary (#2412): the first live test of a job runs the case script
    /// this job is on, which runs the rest under that case's conditions.
    #[cfg(windows)]
    pub(crate) fn tmp_2412(lead: bool) -> bool {
        if std::env::var_os("DRAY_2412_INNER").is_some() {
            return false;
        }
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(r"..\..\..\.github\tmp-2412");
        let cases = std::fs::read_to_string(dir.join("CASES")).unwrap();
        let nth = usize::from(std::env::var_os("DRAY_LIVE_NO_WINGET").is_some());
        let case = cases.lines().nth(nth).unwrap().trim();
        if lead {
            let status = std::process::Command::new(r"C:\Program Files\PowerShell\7\pwsh.exe")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(dir.join("case.ps1"))
                .args(["-Case", case, "-Exe"])
                .arg(std::env::current_exe().unwrap())
                .status()
                .unwrap();
            println!("case {case}: {status}");
        }
        true
    }

    /// Where `DRAY_LIVE_NO_WINGET` is set, as in the workflow's no-winget job,
    /// a live install must take the release route, not a winget left behind.
    fn release_route_only() {
        #[cfg(windows)]
        if std::env::var_os("DRAY_LIVE_NO_WINGET").is_some() {
            assert_eq!(winget(), None, "winget must be gone");
            assert_eq!(scoop(), None, "scoop must be absent");
            println!("no winget: installing from the release");
        }
    }

    /// The real install on a machine with no `gh`, then the same process
    /// finding it: what onboarding's card relies on. Run by
    /// `onboarding-windows.yml` on a runner whose `gh` it removed first.
    #[tokio::test]
    #[ignore = "installs gh for real"]
    async fn live_gh_install_is_found_without_a_restart() {
        #[cfg(windows)]
        if tmp_2412(true) {
            return;
        }
        assert_eq!(crate::binpath::gh().await, None, "gh must be missing first");
        release_route_only();
        assert_eq!(crate::github::install_gh().await, Ok(true));
        let gh = crate::binpath::gh().await.expect("found in this same process");
        let out = std::process::Command::new(&gh).arg("--version").output().unwrap();
        assert!(out.status.success());
        println!("gh found at {}: {}", gh.display(), String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or(""));
    }

    /// Git for Windows installed for real, then a bare `git` from this same
    /// process running: Dray's own git calls are all bare.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "installs Git for real"]
    async fn live_git_install_is_found_without_a_restart() {
        if tmp_2412(false) {
            return;
        }
        assert_eq!(crate::binpath::git_for_windows(), None, "Git must be missing first");
        release_route_only();
        assert_eq!(ensure_git().await, Ok(true));
        let root = crate::binpath::git_for_windows().expect("found in this same process");
        assert!(root.join("bin").join("bash.exe").is_file());
        let out = std::process::Command::new("git").arg("--version").output().unwrap();
        assert!(out.status.success());
        println!("Git at {}: {}", root.display(), String::from_utf8_lossy(&out.stdout).trim());
    }
}
