//! Installs the system tools onboarding needs and a fresh machine lacks, each
//! by a route its maker publishes: `gh` (Homebrew on a Mac, its own release on
//! Windows, GitHub's own apt or rpm repo or the distro's package on Linux),
//! Git for Windows, which Claude Code needs there, Node.js, which pi needs
//! there, and curl on a Linux that has none, which pi's and OpenCode's
//! installers need.
//!
//! **On Windows no one route is trusted** (#2412). winget can be missing, or
//! there with a package list it cannot read; an installer for every user needs
//! an administrator, and its prompt can open behind Dray's window. So each
//! tool has a route that asks nothing and installs for this user alone.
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

use crate::install_error::{ErrorKind, InstallError, InstallStep};

/// Answered when this machine has nothing Dray can install with. The caller
/// sends the reader to the tool's page.
pub const NO_INSTALLER: &str = "no-installer";
/// Linux only: a root install with no way to ask for the password here (no
/// passwordless sudo, no polkit agent). The caller runs it in a terminal,
/// where sudo can ask.
pub const NO_PRIVILEGE: &str = "no-privilege";
/// The reader turned the privilege prompt down.
pub const CANCELLED: &str = "cancelled";

/// For one installer to finish, its own download included, which winget's is.
const TIMEOUT: Duration = Duration::from_secs(30 * 60);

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
pub async fn install_gh() -> Result<(), InstallError> {
    let _turn = one_at_a_time().await;
    #[cfg(windows)]
    let own = match install_own_gh().await {
        Ok(()) => return Ok(()),
        Err(err) => err,
    };
    let ran = match gh_installer().await {
        Ok((command, pkexec)) => run(command, pkexec, "GitHub CLI", InstallStep::PackageManager).await,
        Err(err) => Err(err),
    };
    #[cfg(windows)]
    return ran.map_err(|err| own.or(err));
    #[cfg(not(windows))]
    ran
}

/// gh from its own release, for this user alone, so nothing asks for an
/// administrator and it needs no winget: its MSI, or its zip where Windows
/// won't run that, as a policy on Windows Installer has it.
#[cfg(windows)]
async fn install_own_gh() -> Result<(), InstallError> {
    const REPO: &str = "cli/cli";
    let failed = match install_from_release(REPO, "GitHub CLI", gh_asset, "gh.msi", gh_msi).await {
        Ok(()) => return Ok(()),
        // Not downloaded: the zip comes from the same place.
        Err(err) if err.step != InstallStep::RunInstaller => return Err(err),
        Err(err) => err,
    };
    unpack_gh(REPO).await.map_err(|err| failed.or(err))
}

/// Runs one installer to its end. The reader is told the cause where its exit
/// code names one, else its own last line.
async fn run(mut command: Command, pkexec: bool, what: &str, step: InstallStep) -> Result<(), InstallError> {
    let output = tokio::time::timeout(TIMEOUT, command.stdin(Stdio::null()).kill_on_drop(true).output())
        .await
        .map_err(|_| InstallError::saying(step, ErrorKind::TimedOut, format!("{what} install took too long")))?
        .map_err(|err| {
            let kind = ErrorKind::from_io(&err);
            InstallError::saying(step, kind, format!("could not run the {what} installer: {err}"))
        })?;
    if output.status.success() {
        return Ok(());
    }
    // pkexec's own codes: 126 is the dialog dismissed, 127 no agent to ask
    // with, or not allowed.
    if pkexec {
        match output.status.code() {
            Some(126) => return Err(InstallError::saying(step, ErrorKind::Cancelled, CANCELLED)),
            Some(127) => return Err(InstallError::saying(step, ErrorKind::NeedsAdmin, NO_PRIVILEGE)),
            _ => {}
        }
    }
    let text = format!("{}\n{}", decoded(&output.stdout), decoded(&output.stderr));
    let coded = match output.status.code().map_or(ErrorKind::Unknown, ErrorKind::from_exit) {
        // winget passes on its installer's code in words alone.
        ErrorKind::Unknown => exit_code_said(&text).map_or(ErrorKind::Unknown, ErrorKind::from_exit),
        kind => kind,
    };
    if coded != ErrorKind::Unknown {
        return Err(InstallError::known(step, coded, what));
    }
    let said = text.lines().map(str::trim).filter(|line| !line.is_empty()).next_back();
    Err(InstallError::saying(
        step,
        ErrorKind::from_words(&text),
        said.map_or_else(|| format!("{what} install failed"), String::from),
    ))
}

/// What an installer printed. msiexec writes UTF-16 into a pipe.
fn decoded(printed: &[u8]) -> String {
    if !printed.contains(&0) {
        return String::from_utf8_lossy(printed).into_owned();
    }
    let units: Vec<u16> = printed.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    String::from_utf16_lossy(&units)
}

/// The code in winget's "Installer failed with exit code: 1602".
fn exit_code_said(text: &str) -> Option<i32> {
    let (_, after) = text.rsplit_once("exit code: ")?;
    let digits = after.split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse::<u32>().ok().map(|code| code as i32)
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
async fn gh_installer() -> Result<(Command, bool), InstallError> {
    // The Mac keeps its own sentinel: onboarding sends a Mac with no
    // Homebrew to GitHub's page, which offers the .pkg.
    let brew = brew().ok_or_else(|| InstallError::saying(InstallStep::Prepare, ErrorKind::NoInstaller, "no-brew"))?;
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
async fn gh_installer() -> Result<(Command, bool), InstallError> {
    if let Some(winget) = winget() {
        return Ok((winget_install(winget, "GitHub.cli"), false));
    }
    if let Some(scoop) = scoop() {
        let mut command = crate::platform::powershell();
        command.args(["-NonInteractive", "-File"]).arg(scoop).args(["install", "gh"]);
        return Ok((command, false));
    }
    Err(InstallError::no_installer())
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

/// Makes sure Git for Windows is here, and puts its `cmd` folder on this
/// process's `PATH` so Dray's own `git` calls find it without a restart.
/// Claude Code needs its Git Bash; an agent's children get its folders from
/// [`crate::binpath`]'s known dirs. `Ok(true)` where it installed Git just now.
#[cfg(windows)]
pub async fn ensure_git() -> Result<bool, String> {
    crate::install_error::remember(crate::analytics::OnboardingStep::GitInstall, None, find_or_install_git().await)
}

#[cfg(windows)]
async fn find_or_install_git() -> Result<bool, InstallError> {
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
    let ran = install_git().await;
    match crate::binpath::git_for_windows() {
        Some(root) => {
            adopt_git(&root);
            Ok(true)
        }
        None => ran.and(Err(not_found("Git"))),
    }
}

/// Git by winget, then by its own installer, then unpacked for this user
/// alone, which needs no administrator and shows no prompt.
#[cfg(windows)]
async fn install_git() -> Result<(), InstallError> {
    const REPO: &str = "git-for-windows/git";
    let here = || crate::binpath::git_for_windows().is_some();
    let mut failed = match winget() {
        Some(winget) => run(winget_install(winget, "Git.Git"), false, "Git", InstallStep::PackageManager).await.err(),
        None => Some(InstallError::no_installer()),
    };
    // Turned down once, the administrator prompt is not raised again.
    if !here() && failed.as_ref().is_none_or(|err| err.kind != ErrorKind::Cancelled) {
        let own = install_from_release(REPO, "Git", git_asset, "git-setup.exe", git_setup).await.err();
        failed = either(failed, own);
    }
    if !here() {
        failed = either(failed, unpack_git(REPO).await.err());
    }
    match failed {
        Some(err) if !here() => Err(err),
        _ => Ok(()),
    }
}

/// The failure worth telling out of two routes'.
#[cfg(windows)]
fn either(first: Option<InstallError>, then: Option<InstallError>) -> Option<InstallError> {
    match (first, then) {
        (Some(first), Some(then)) => Some(first.or(then)),
        // A route that ran clean and left nothing says less than one that
        // failed.
        (first, then) => first.or(then),
    }
}

/// `what`'s installer ran clean, and Dray can't find what it installed.
pub fn not_found(what: &str) -> InstallError {
    let said = format!("{what} installed, but Dray can't find it");
    InstallError::saying(InstallStep::FindTool, ErrorKind::NotFound, said)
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

/// Git for Windows unpacked rather than installed: the same tools, Git Bash
/// included, where MinGit ships without it.
#[cfg_attr(not(windows), allow(dead_code))]
fn portable_git_asset<'a>(assets: &'a [Asset], arch: &str) -> Option<&'a Asset> {
    let suffix = match arch {
        "x86_64" => "-64-bit.7z.exe",
        "aarch64" => "-arm64.7z.exe",
        _ => return None,
    };
    assets.iter().find(|a| a.name.starts_with("PortableGit-") && a.name.ends_with(suffix))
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
    gh_file(assets, arch, "msi")
}

/// The same `gh.exe` in a zip.
#[cfg_attr(not(windows), allow(dead_code))]
fn gh_zip_asset<'a>(assets: &'a [Asset], arch: &str) -> Option<&'a Asset> {
    gh_file(assets, arch, "zip")
}

#[cfg_attr(not(windows), allow(dead_code))]
fn gh_file<'a>(assets: &'a [Asset], arch: &str, extension: &str) -> Option<&'a Asset> {
    let cpu = match arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "386",
        _ => return None,
    };
    let suffix = format!("_windows_{cpu}.{extension}");
    assets.iter().find(|a| a.name.starts_with("gh_") && a.name.ends_with(&suffix))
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

/// The two ways nodejs.org ships Node for Windows: an installer for every
/// user, and a folder in a zip.
#[derive(Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
enum NodeFile {
    Msi,
    Zip,
}

/// Node's file name for `version` on this CPU.
#[cfg_attr(not(windows), allow(dead_code))]
fn node_file_name(version: &str, arch: &str, file: NodeFile) -> Option<String> {
    let cpu = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(match file {
        NodeFile::Msi => format!("node-{version}-{cpu}.msi"),
        NodeFile::Zip => format!("node-{version}-win-{cpu}.zip"),
    })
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
    let mut command = Command::new(crate::platform::system32().join("msiexec.exe"));
    command
        .arg("/i")
        .arg(msi)
        .args(["/qn", "/norestart", "ALLUSERS=2", "MSIINSTALLPERUSER=1"])
        .creation_flags(crate::platform::CREATE_NO_WINDOW);
    command
}

/// Node.js's MSI, run with no UI by an elevated msiexec: it installs only for
/// every user, so it needs the UAC prompt winget's Node package raises too.
/// Its exit code is msiexec's, or 1223 for a prompt turned down.
#[cfg(windows)]
fn node_msi(msi: &std::path::Path) -> Command {
    let mut command = crate::platform::powershell();
    command
        .args(["-NonInteractive", "-Command"])
        .arg(concat!(
            "try{$p=Start-Process msiexec.exe -ArgumentList '/i',('\"'+$env:DRAY_MSI+'\"'),'/qn','/norestart' -Verb RunAs -Wait -PassThru}",
            "catch{Write-Output \"$_\";exit 1223};",
            "if($p.ExitCode -notin 0,3010){Write-Output \"Node.js installer exited $($p.ExitCode)\";exit $p.ExitCode}",
        ))
        .env("DRAY_MSI", msi);
    command
}

/// An installer to fetch: where, its size, and the sha256 its maker publishes.
#[cfg(windows)]
struct Download {
    url: String,
    size: u64,
    sha256: String,
}

/// Installs `what` from the latest release of GitHub's `repo`: the installer
/// `pick` names for this CPU, then run by `command`.
#[cfg(windows)]
async fn install_from_release(
    repo: &str,
    what: &str,
    pick: for<'a> fn(&'a [Asset], &str) -> Option<&'a Asset>,
    file_name: &str,
    command: fn(&std::path::Path) -> Command,
) -> Result<(), InstallError> {
    let download = release_download(repo, what, pick).await?;
    install_downloaded(what, download, file_name, command).await
}

/// `what`'s newest installer could not be looked up.
#[cfg(windows)]
fn no_lookup(what: &str, err: reqwest::Error) -> InstallError {
    InstallError::known(InstallStep::FindInstaller, ErrorKind::from_download(&err), what)
}

/// Dray read `what`'s listing and it names nothing to install here.
#[cfg(windows)]
fn no_listing(kind: ErrorKind, said: String) -> InstallError {
    InstallError::saying(InstallStep::FindInstaller, kind, said)
}

/// The asset `pick` names in `repo`'s latest release, with the sha256 GitHub
/// publishes for it. GitHub's API first, then the release's own page: the API
/// answers 60 reads an hour an address, which one office can share.
#[cfg(windows)]
async fn release_download(
    repo: &str,
    what: &str,
    pick: for<'a> fn(&'a [Asset], &str) -> Option<&'a Asset>,
) -> Result<Download, InstallError> {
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
    let assets = match lookup.await {
        Ok(release) => release.assets,
        Err(err) => page_assets(repo).await.map_err(|_| no_lookup(what, err))?,
    };
    let asset = pick(&assets, std::env::consts::ARCH)
        .ok_or_else(|| no_listing(ErrorKind::Unsupported, format!("no {what} installer for this PC")))?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or_else(|| no_listing(ErrorKind::Checksum, format!("the {what} installer has no published checksum")))?;
    let size = match asset.size {
        0 => remote_size(&asset.browser_download_url)
            .await
            .map_err(|err| no_lookup(what, err))?
            .ok_or_else(|| no_listing(ErrorKind::Unknown, format!("the {what} installer's size is unknown")))?,
        size => size,
    };
    Ok(Download { url: asset.browser_download_url.clone(), size, sha256: sha256.to_string() })
}

/// `repo`'s latest release off github.com, which `releases/latest` forwards to.
#[cfg(windows)]
async fn page_assets(repo: &str) -> Result<Vec<Asset>, reqwest::Error> {
    let get = |url: String| async move {
        crate::http().get(url).timeout(Duration::from_secs(30)).send().await?.error_for_status()
    };
    let latest = get(format!("https://github.com/{repo}/releases/latest")).await?;
    let tag = latest.url().path_segments().and_then(|mut parts| parts.next_back()).unwrap_or_default().to_string();
    let page = get(format!("https://github.com/{repo}/releases/expanded_assets/{tag}")).await?.text().await?;
    Ok(assets_on_page(&page, repo))
}

/// Each asset linked on a release's page, and the sha256 beside it. The page
/// gives no exact size.
#[cfg_attr(not(windows), allow(dead_code))]
fn assets_on_page(page: &str, repo: &str) -> Vec<Asset> {
    let link = format!("href=\"/{repo}/releases/download/");
    page.split(&link)
        .skip(1)
        .filter_map(|part| {
            let (path, rest) = part.split_once('"')?;
            let sha256 = rest.split_once("sha256:").and_then(|(_, hash)| hash.get(..64)).filter(|hash| hash.chars().all(|c| c.is_ascii_hexdigit()));
            Some(Asset {
                name: path.rsplit('/').next()?.to_string(),
                browser_download_url: format!("https://github.com/{repo}/releases/download/{path}"),
                size: 0,
                digest: sha256.map(|hash| format!("sha256:{hash}")),
            })
        })
        .collect()
}

#[cfg(windows)]
async fn remote_size(url: &str) -> Result<Option<u64>, reqwest::Error> {
    let head = crate::http().head(url).timeout(Duration::from_secs(30)).send().await?.error_for_status()?;
    Ok(head.headers().get(reqwest::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse().ok()))
}

/// Node.js's newest LTS for this CPU off nodejs.org's own index, its sha256
/// from that release's `SHASUMS256.txt` and its size from a HEAD.
#[cfg(windows)]
async fn node_download(file: NodeFile) -> Result<Download, InstallError> {
    const DIST: &str = "https://nodejs.org/dist";
    let failed = |err: reqwest::Error| no_lookup("Node.js", err);
    let missing = |said: &str| no_listing(ErrorKind::Unknown, said.into());
    let get = |url: String| crate::http().get(url).timeout(Duration::from_secs(30));
    let index: Vec<NodeRelease> =
        get(format!("{DIST}/index.json")).send().await.and_then(|r| r.error_for_status()).map_err(failed)?.json().await.map_err(failed)?;
    let version = node_lts(&index).ok_or_else(|| missing("no Node.js LTS release listed"))?;
    let name = node_file_name(version, std::env::consts::ARCH, file)
        .ok_or_else(|| no_listing(ErrorKind::Unsupported, "no Node.js installer for this PC".into()))?;
    let sums = get(format!("{DIST}/{version}/SHASUMS256.txt"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(failed)?
        .text()
        .await
        .map_err(failed)?;
    let sha256 = sha256_listed(&sums, &name)
        .ok_or_else(|| no_listing(ErrorKind::Checksum, "the Node.js installer has no published checksum".into()))?
        .to_string();
    let url = format!("{DIST}/{version}/{name}");
    let size = remote_size(&url)
        .await
        .map_err(failed)?
        .ok_or_else(|| missing("the Node.js installer's size is unknown"))?;
    Ok(Download { url, size, sha256 })
}

/// Fetches `download` into a fresh folder under `file_name`, refusing it
/// unless size and sha256 match, runs `command` on it, and clears it away. A
/// dropped connection gets one more try.
#[cfg(windows)]
async fn install_downloaded(
    what: &str,
    download: Download,
    file_name: &str,
    command: impl FnOnce(&std::path::Path) -> Command,
) -> Result<(), InstallError> {
    // A fixed name, not the listing's: that is text from the network.
    let dir = std::env::temp_dir().join(format!("dray-install-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| InstallError::known(InstallStep::DownloadInstaller, ErrorKind::from_io(&err), what))?;
    let file = dir.join(file_name);
    let mut fetched = fetch(what, &download, &file).await;
    if fetched.as_ref().is_err_and(|err| err.kind.is_network()) {
        fetched = fetch(what, &download, &file).await;
    }
    let result = match fetched {
        Ok(()) => run(command(&file), false, what, InstallStep::RunInstaller).await,
        Err(err) => Err(err),
    };
    let _ = tokio::fs::remove_dir_all(&dir).await;
    result
}

#[cfg(windows)]
async fn fetch(what: &str, download: &Download, file: &std::path::Path) -> Result<(), InstallError> {
    let fetched = crate::download::download_verified(&download.url, file, download.size, &download.sha256, || false, |_| {});
    let kind = match tokio::time::timeout(TIMEOUT, fetched).await {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(err)) => ErrorKind::from_download(err.as_ref()),
        Err(_) => {
            let said = format!("{what} install took too long");
            return Err(InstallError::saying(InstallStep::DownloadInstaller, ErrorKind::TimedOut, said));
        }
    };
    Err(InstallError::known(InstallStep::DownloadInstaller, kind, what))
}

/// Unpacks `what` with `command` into a folder beside `target`, then moves
/// `inner` of it into place whole, so a cut-short unpack never reads as an
/// install. Only then does `replace` take away what was there; without it, a
/// folder with files in it is not Dray's to clear, and the move fails.
#[cfg(windows)]
async fn unpack(
    what: &str,
    download: Download,
    file_name: &str,
    target: &std::path::Path,
    inner: &str,
    replace: bool,
    command: impl FnOnce(&std::path::Path, &std::path::Path) -> Command,
) -> Result<(), InstallError> {
    let failed = |err: std::io::Error| InstallError::known(InstallStep::RunInstaller, ErrorKind::from_io(&err), what);
    let staging = target.with_file_name(format!(".dray-{}", uuid::Uuid::new_v4()));
    let result = async {
        tokio::fs::create_dir_all(&staging).await.map_err(failed)?;
        install_downloaded(what, download, file_name, |file| command(file, &staging)).await?;
        let from = if inner.is_empty() { staging.clone() } else { staging.join(inner) };
        swap_in(&from, target, replace).await.map_err(failed)
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&staging).await;
    result
}

/// Moves the folder `from` to `target`. With `replace`, one already there is
/// moved aside first, put back if the new one cannot land, and deleted after.
#[cfg_attr(not(windows), allow(dead_code))]
async fn swap_in(from: &std::path::Path, target: &std::path::Path, replace: bool) -> std::io::Result<()> {
    // Goes only where empty.
    let _ = tokio::fs::remove_dir(target).await;
    if !replace || !target.exists() {
        return rename_patiently(from, target).await;
    }
    let old = target.with_file_name(format!(".dray-old-{}", uuid::Uuid::new_v4()));
    rename_patiently(target, &old).await?;
    if let Err(err) = rename_patiently(from, target).await {
        let _ = rename_patiently(&old, target).await;
        return Err(err);
    }
    let _ = tokio::fs::remove_dir_all(&old).await;
    Ok(())
}

/// Antivirus holds files just written open for a moment.
#[cfg_attr(not(windows), allow(dead_code))]
async fn rename_patiently(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let mut tries = 0;
    while let Err(err) = tokio::fs::rename(from, to).await {
        tries += 1;
        if tries > 20 || !cfg!(windows) {
            return Err(err);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Ok(())
}

/// `%LOCALAPPDATA%\Programs\Git`, where Git's own installer puts a copy for
/// one user and [`crate::binpath::git_for_windows`] looks.
#[cfg(windows)]
async fn unpack_git(repo: &str) -> Result<(), InstallError> {
    let target = local_app_data("Git")?.join("Programs").join("Git");
    let download = release_download(repo, "Git", portable_git_asset).await?;
    unpack("Git", download, "git-portable.exe", &target, "", false, |exe, into| {
        let mut out = std::ffi::OsString::from("-o");
        out.push(into);
        let mut command = Command::new(exe);
        command.arg("-y").arg(out).creation_flags(crate::platform::CREATE_NO_WINDOW);
        command
    })
    .await?;
    add_to_user_path(&target.join("cmd"));
    Ok(())
}

/// `%LOCALAPPDATA%\Programs\GitHub CLI`, where its MSI puts a copy for one
/// user and [`crate::binpath`] looks.
#[cfg(windows)]
async fn unpack_gh(repo: &str) -> Result<(), InstallError> {
    let target = local_app_data("GitHub CLI")?.join("Programs").join("GitHub CLI");
    let download = release_download(repo, "GitHub CLI", gh_zip_asset).await?;
    unpack("GitHub CLI", download, "gh.zip", &target, "bin", false, unzip).await?;
    add_to_user_path(&target);
    Ok(())
}

/// By Windows' own tar, since a GNU one on `PATH` reads no zip.
#[cfg(windows)]
fn unzip(zip: &std::path::Path, into: &std::path::Path) -> Command {
    let mut command = Command::new(crate::platform::system32().join("tar.exe"));
    command.arg("-xf").arg(zip).arg("-C").arg(into).creation_flags(crate::platform::CREATE_NO_WINDOW);
    command
}

#[cfg(windows)]
fn local_app_data(what: &str) -> Result<PathBuf, InstallError> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| InstallError::known(InstallStep::RunInstaller, ErrorKind::Unknown, what))
}

/// `dir` on the user's own `PATH`, for their terminals. Best effort, since Dray
/// finds what it unpacked without it.
#[cfg(windows)]
fn add_to_user_path(dir: &std::path::Path) {
    if let Err(err) = crate::platform::user_path::ensure(dir) {
        eprintln!("PATH: {err}");
    }
}

/// Where pi's own installer unpacks Node.js for one user, and Dray does the
/// same, so either finds the other's.
#[cfg(windows)]
pub fn pi_node_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("pi-node").join("current"))
}

/// Makes sure a Node.js pi can install on is here, 22.19 or newer, and first on
/// this process's `PATH` for the installer to find. With none here it is
/// unpacked for this user alone, which needs no administrator. An older one is
/// upgraded by winget or Node's own installer: a second copy would lose to it
/// in the reader's terminal. pi's `install.ps1` installs Node itself only when
/// it can ask.
#[cfg(windows)]
pub async fn ensure_node() -> Result<(), InstallError> {
    if adopt_node().await {
        return Ok(());
    }
    let ran = match node_version("node".as_ref()).await {
        None => unpack_node().await,
        Some(_) => match winget() {
            Some(winget) => run(winget_install(winget, "OpenJS.NodeJS.LTS"), false, "Node.js", InstallStep::PackageManager).await,
            None => match node_download(NodeFile::Msi).await {
                Ok(download) => install_downloaded("Node.js", download, "node.msi", node_msi).await,
                Err(err) => Err(err),
            },
        },
    };
    if adopt_node().await {
        return Ok(());
    }
    ran.and(Err(not_found("Node.js")))
}

/// Puts the first Node.js new enough for pi first on this process's `PATH`.
#[cfg(windows)]
async fn adopt_node() -> bool {
    let fits = |version: Option<String>| version.is_some_and(|v| node_fits_pi(&v));
    if fits(node_version("node".as_ref()).await) {
        return true;
    }
    let machine = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("nodejs"));
    for dir in [machine, pi_node_dir()].into_iter().flatten() {
        if fits(node_version(&dir.join("node.exe")).await) {
            put_first_on_path(dir);
            return true;
        }
    }
    false
}

#[cfg(windows)]
async fn unpack_node() -> Result<(), InstallError> {
    let target = pi_node_dir().ok_or_else(|| InstallError::known(InstallStep::RunInstaller, ErrorKind::Unknown, "Node.js"))?;
    let download = node_download(NodeFile::Zip).await?;
    let folder = download.url.rsplit('/').next().unwrap_or_default().trim_end_matches(".zip").to_string();
    // Replaced: any here is too old for pi, or `adopt_node` had taken it, and
    // nothing but pi's Node is ever here.
    unpack("Node.js", download, "node.zip", &target, &folder, true, unzip).await?;
    add_to_user_path(&target);
    Ok(())
}

#[cfg(windows)]
async fn node_version(node: &std::path::Path) -> Option<String> {
    let mut command = Command::new(node);
    command.arg("--version").stdin(Stdio::null()).creation_flags(crate::platform::CREATE_NO_WINDOW);
    match tokio::time::timeout(Duration::from_secs(10), command.output()).await {
        Ok(Ok(out)) if out.status.success() => Some(String::from_utf8_lossy(&out.stdout).into_owned()),
        _ => None,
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
async fn gh_installer() -> Result<(Command, bool), InstallError> {
    // Linuxbrew needs no root, so it goes first where the reader has it.
    if let Some(brew) = linuxbrew() {
        return Ok((brew_install(&brew), false));
    }
    as_root(gh_script(&system_has).ok_or_else(InstallError::no_installer)?).await
}

/// Installs curl, for an agent installer that fetches with it inside: pi's
/// and OpenCode's. Fresh Ubuntu desktops ship wget and no curl.
#[cfg(target_os = "linux")]
pub async fn install_curl() -> Result<(), InstallError> {
    let (command, pkexec) = as_root(package_script("curl", &system_has).ok_or_else(InstallError::no_installer)?).await?;
    run(command, pkexec, "curl", InstallStep::PackageManager).await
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
async fn as_root(script: String) -> Result<(Command, bool), InstallError> {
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
    Err(InstallError::no_privilege())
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
mod tests {
    use super::*;
    use crate::analytics::OnboardingStep;
    use crate::install_error::latest;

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
        assert_eq!(name(portable_git_asset(&git, "x86_64")).as_deref(), Some("PortableGit-2.52.0-64-bit.7z.exe"));
        assert_eq!(name(portable_git_asset(&git, "aarch64")).as_deref(), Some("PortableGit-2.52.0-arm64.7z.exe"));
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
        assert_eq!(name(gh_zip_asset(&gh, "x86_64")).as_deref(), Some("gh_2.83.0_windows_amd64.zip"));
        assert_eq!(name(gh_zip_asset(&gh, "aarch64")), None);
    }

    /// What was there goes only once the new folder is in its place.
    #[tokio::test]
    async fn an_old_folder_stays_until_the_new_one_lands() {
        let dir = std::env::temp_dir().join(format!("dray-swap-{}", uuid::Uuid::new_v4()));
        let (new, target) = (dir.join("new"), dir.join("current"));
        let write = |at: &std::path::Path, text: &str| {
            std::fs::create_dir_all(at).unwrap();
            std::fs::write(at.join("v"), text).unwrap();
        };
        let here = || std::fs::read_to_string(target.join("v")).unwrap();
        write(&target, "old");
        assert!(swap_in(&dir.join("missing"), &target, true).await.is_err());
        assert_eq!(here(), "old");
        write(&new, "new");
        assert!(swap_in(&new, &target, false).await.is_err());
        assert_eq!(here(), "old");
        swap_in(&new, &target, true).await.unwrap();
        assert_eq!(here(), "new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// As github.com draws a release, each hash written three times over.
    #[test]
    fn a_release_page_lists_its_assets() {
        let (gh, sums) = ("a1".repeat(32), "b2".repeat(32));
        let page = format!(
            r#"<a href="/cli/cli/releases/download/v2.108.0/gh_2.108.0_checksums.txt" rel="nofollow"><span>gh</span></a>
            <clipboard-copy value="sha256:{sums}">sha256:{sums}</clipboard-copy>
            <a href="/cli/cli/releases/download/v2.108.0/gh_2.108.0_windows_amd64.msi"><span>sha256:{gh}</span></a>
            <a href="/cli/cli/releases/download/v2.108.0/gh_2.108.0_windows_arm64.msi">no hash</a>"#
        );
        let assets = assets_on_page(&page, "cli/cli");
        assert_eq!(assets.len(), 3);
        let msi = gh_asset(&assets, "x86_64").unwrap();
        assert_eq!(msi.browser_download_url, "https://github.com/cli/cli/releases/download/v2.108.0/gh_2.108.0_windows_amd64.msi");
        assert_eq!(msi.digest, Some(format!("sha256:{gh}")));
        assert_eq!(gh_asset(&assets, "aarch64").unwrap().digest, None);
        assert!(assets_on_page("<html>Not found</html>", "cli/cli").is_empty());
    }

    #[test]
    fn windows_installer_is_read_in_utf_16() {
        let wide: Vec<u8> = "Blocked by policy.\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decoded(&wide), "Blocked by policy.\r\n");
        assert_eq!(decoded("gh installé".as_bytes()), "gh installé");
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
        let name = |arch, file| node_file_name("v24.12.0", arch, file);
        assert_eq!(name("x86_64", NodeFile::Msi).as_deref(), Some("node-v24.12.0-x64.msi"));
        assert_eq!(name("aarch64", NodeFile::Msi).as_deref(), Some("node-v24.12.0-arm64.msi"));
        assert_eq!(name("x86_64", NodeFile::Zip).as_deref(), Some("node-v24.12.0-win-x64.zip"));
        assert_eq!(name("x86", NodeFile::Zip), None);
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
    /// finding it and showing a sign-in code: what onboarding's card relies on. Run by
    /// `onboarding-windows.yml` on a runner whose `gh` it removed first.
    #[tokio::test]
    #[ignore = "installs gh for real"]
    async fn live_gh_install_is_found_without_a_restart() {
        #[cfg(windows)]
        assert_eq!(crate::binpath::gh().await, None, "gh must be missing first");
        release_route_only();
        let ran = crate::github::install_gh().await;
        assert_eq!(ran, Ok(true), "reported as {:?}", latest(OnboardingStep::GithubInstall, None));
        let gh = crate::binpath::gh().await.expect("found in this same process");
        let out = std::process::Command::new(&gh).arg("--version").output().unwrap();
        assert!(out.status.success());
        println!("gh found at {}: {}", gh.display(), String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or(""));
        #[cfg(feature = "serve")]
        {
            let asked = std::time::Instant::now();
            let started = crate::agent_login::start("gh".into()).await;
            crate::agent_login::cancel().await;
            started.expect("the new gh shows its sign-in code");
            println!("its sign-in code after {:?}", asked.elapsed());
            // PROBE: an old gh, removed before review.
            #[cfg(windows)]
            {
                let dir = std::env::temp_dir().join("dray-old-gh");
                std::fs::create_dir_all(&dir).unwrap();
                let url = "https://github.com/cli/cli/releases/download/v2.14.0/gh_2.14.0_windows_amd64.zip";
                std::process::Command::new("curl.exe").args(["-sSL", "-o", "gh.zip", url]).current_dir(&dir).status().unwrap();
                std::process::Command::new("C:/Windows/System32/tar.exe").args(["-xf", "gh.zip"]).current_dir(&dir).status().unwrap();
                let path = std::env::var_os("PATH").unwrap();
                std::env::set_var("PATH", std::env::join_paths([dir.join("bin")].into_iter().chain(std::env::split_paths(&path))).unwrap());
                crate::binpath::forget_gh();
                let gh = crate::binpath::gh().await.unwrap();
                let asked = std::time::Instant::now();
                let started = crate::agent_login::start("gh".into()).await.map(|_| ());
                println!("OLD {} {started:?} after {:?}", gh.display(), asked.elapsed());
                println!("OLD wait {:?}", crate::agent_login::wait().await);
                crate::agent_login::cancel().await;
            }
        }
    }

    /// Git for Windows installed for real, then a bare `git` from this same
    /// process running: Dray's own git calls are all bare.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "installs Git for real"]
    async fn live_git_install_is_found_without_a_restart() {
        assert_eq!(crate::binpath::git_for_windows(), None, "Git must be missing first");
        release_route_only();
        let ran = ensure_git().await;
        assert_eq!(ran, Ok(true), "reported as {:?}", latest(OnboardingStep::GitInstall, None));
        let root = crate::binpath::git_for_windows().expect("found in this same process");
        assert!(root.join("bin").join("bash.exe").is_file());
        let out = std::process::Command::new("git").arg("--version").output().unwrap();
        assert!(out.status.success());
        println!("Git at {}: {}", root.display(), String::from_utf8_lossy(&out.stdout).trim());
    }
}
