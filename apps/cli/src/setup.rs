//! `dray server`: what makes a machine a Dray server. `setup`, `service` and
//! `serve` are its spellings before, still answered. See apps/desktop/SETUP-PLAN.md.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use clap::{Args, Subcommand};

#[derive(Args)]
pub struct Install {
    /// Install these without asking, which is how a run with no terminal
    /// installs anything: git, gh, claude_code, codex, pi, omp, fx, grok, opencode, antigravity, and on
    /// Linux browser and ffmpeg.
    #[arg(long, alias = "install", value_delimiter = ',', value_name = "TOOL")]
    tools: Vec<String>,
}

/// Caddy's split: `run` in this terminal, `start` in the background.
#[derive(Subcommand)]
pub enum ServerCommand {
    /// Install what this machine is missing to run Dray, then start the
    /// server in the background.
    Install(Install),
    /// Run the server in the background, surviving logout and reboot. On a
    /// Mac, only where the Dray app is not installed.
    Start,
    /// Run the server in this terminal. On a Mac, only where the Dray app is
    /// not installed.
    Run(Run),
    /// Stop the server and remove it from the background.
    Stop,
    /// Show whether the server is running, and its tunnel address.
    Status,
    /// Keep a public address in front of the server, the same one across
    /// restarts, or take it down.
    Tunnel {
        #[arg(value_enum)]
        state: OnOff,
        /// Over Dray's relay, or over your tailnet alone. Kept from last time
        /// when absent; changing it changes the address.
        #[arg(long, value_enum)]
        via: Option<Via>,
    },
    /// Show a QR code the Dray iPhone app scans to add this server.
    Pair,
    /// Connect Grok, Claude or ChatGPT to this server over MCP, list the
    /// ones connected, or sign one out.
    #[command(subcommand, hide = !dray_proto::REMOTE_MCP)]
    Assistant(AssistantCommand),
}

#[derive(Subcommand)]
pub enum AssistantCommand {
    /// Print the MCP URL to add as a custom connector, and a one-time code
    /// its sign-in asks for. Turns on the public address if it is off.
    Add {
        /// Let it list and read sessions, never start, message or stop them.
        #[arg(long)]
        read_only: bool,
    },
    /// List the assistants signed in to this server.
    Ls,
    /// Sign an assistant out, by the id `ls` shows.
    Revoke { id: String },
}

pub fn server(command: ServerCommand) -> Result<(), String> {
    match command {
        ServerCommand::Install(args) => setup(args),
        ServerCommand::Start => service(ServiceCommand::Start),
        ServerCommand::Run(args) => serve(args),
        ServerCommand::Stop => service(ServiceCommand::Uninstall),
        ServerCommand::Status => service(ServiceCommand::Status),
        ServerCommand::Tunnel { state, via } => service(ServiceCommand::Tunnel { state, via }),
        ServerCommand::Pair => pair(),
        ServerCommand::Assistant(command) => assistant(command),
    }
}

/// Asks the server whose home this is, like [`set_remote_access`]: pairing
/// lives in that server's memory.
fn assistant(command: AssistantCommand) -> Result<(), String> {
    use dray_proto::{AssistantRef, PairAssistant, Request, Response};
    let endpoint = dray_proto::endpoint().ok_or("could not resolve your home directory")?;
    let revoking = matches!(command, AssistantCommand::Revoke { .. });
    let request = match command {
        AssistantCommand::Add { read_only } => {
            eprintln!("{DIM}Starting the public address if it is off. The first time takes about a minute.{RESET}");
            Request::PairAssistant(PairAssistant { read_only })
        }
        AssistantCommand::Ls => Request::ListAssistants,
        AssistantCommand::Revoke { id } => Request::RevokeAssistant(AssistantRef { id }),
    };
    match super::send_to(&endpoint, request)? {
        Response::AssistantPairing { url, code, expires_in_secs, read_only, user } => {
            let reach = if read_only {
                "Read-only: it can list and read sessions."
            } else {
                "Full access: it can do what you can do with Dray here."
            };
            let whose = user.map(|u| format!("It connects as {u}, and stops when they lose access. ")).unwrap_or_default();
            println!(
                "In Grok, Claude or ChatGPT, add a custom connector with this URL:\n\n   {url}\n\n\
                 When it asks you to sign in, enter this code:\n\n   {code}\n\n\
                 To Claude Code, Codex or another agent, say:\n\n   \
                 Run `curl -s {url}` and follow what it prints to connect yourself. My pairing code is {code}.\n\n\
                 {DIM}Good once, for {} minutes. {whose}{reach}{RESET}",
                expires_in_secs / 60
            );
            Ok(())
        }
        Response::Assistants { assistants } => {
            if revoking {
                eprintln!("Signed out.");
            }
            if assistants.is_empty() {
                println!("No assistants connected. Connect one: dray server assistant add");
            }
            for a in assistants {
                let used = a.last_used.split('T').next().unwrap_or_default().to_string();
                println!("{}  {}  {}  last used {used}", a.id, a.name, a.access);
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(format!("unexpected answer from the server: {other:?}")),
    }
}

/// Links this machine's server to an org: prints where to approve the code,
/// then waits while the server polls drayhq.com. The server runs the flow,
/// so leaving early stops only the waiting.
pub fn login() -> Result<(), String> {
    use dray_proto::{Request, Response};
    let endpoint = dray_proto::endpoint().ok_or("could not resolve your home directory")?;
    let status = || match super::send_to(&endpoint, Request::LinkStatus)? {
        Response::LinkStatus { linked, pending, error } => Ok((linked, pending, error)),
        Response::Error { message } => Err(message),
        other => Err(format!("unexpected answer from the server: {other:?}")),
    };
    let (before, _, _) = status()?;
    let (url, short_url, code, expires_in_secs) = match super::send_to(&endpoint, Request::Login)? {
        Response::LinkPending { url, short_url, code, expires_in_secs } => (url, short_url, code, expires_in_secs),
        Response::Error { message } => return Err(message),
        other => return Err(format!("unexpected answer from the server: {other:?}")),
    };
    if let Some(org) = &before {
        println!("{DIM}Linked to {} now. Approving in another org moves it there.{RESET}\n", org.name);
    }
    println!(
        "Open this page and approve the code:\n\n   {url}\n\n\
         Or go to {short_url} and enter {code}.\n\n\
         {DIM}Waiting for approval. The code is good for {} minutes.{RESET}",
        expires_in_secs / 60
    );
    // A little past the code's life, so the server's own verdict is what ends it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(expires_in_secs + 30);
    while std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_secs(2));
        match status()? {
            (_, true, _) => continue,
            (_, false, Some(error)) => return Err(error),
            (Some(org), false, None) => {
                println!("Linked to {}.", org.name);
                return Ok(());
            }
            (None, false, None) => return Err("The link stopped before it finished.".into()),
        }
    }
    Err("The code expired before anyone approved it.".into())
}

/// Unlinks this machine's server from its org, on drayhq.com too.
pub fn logout() -> Result<(), String> {
    use dray_proto::{Request, Response};
    let endpoint = dray_proto::endpoint().ok_or("could not resolve your home directory")?;
    match super::send_to(&endpoint, Request::Logout)? {
        Response::Unlinked { org, warning } => {
            println!("Unlinked from {}.", org.name);
            if let Some(warning) = warning {
                eprintln!("{warning}");
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(format!("unexpected answer from the server: {other:?}")),
    }
}

/// The phone's pairing QR, for a server with no app to draw it. Light
/// modules are the blocks, since a terminal is usually light text on dark.
fn pair() -> Result<(), String> {
    use qrcode::render::unicode::Dense1x2;
    let url = tunnel_address()?.ok_or("the server has no public address yet. Turn it on: dray server tunnel on")?;
    let link = dray_proto::pair_link(&url, &serve_token()?, &dray_proto::pair_name(&dray_home()?));
    let code = qrcode::QrCode::new(link).map_err(|e| e.to_string())?;
    let art = code.render::<Dense1x2>().dark_color(Dense1x2::Light).light_color(Dense1x2::Dark).build();
    println!(
        "{art}\n\nPoint the iPhone's Camera at this, or scan it from Dray's Add server.\n\n\
         {DIM}Anyone holding it can use this server.{RESET}"
    );
    Ok(())
}

#[derive(Subcommand)]
pub enum ServiceCommand {
    /// Run the server in the background, surviving logout and reboot.
    Start,
    /// Show whether the server is running, and its tunnel address.
    Status,
    /// Stop the server and remove it from the background.
    Uninstall,
    /// Keep a public address in front of the server, the same one across
    /// restarts, or take it down.
    Tunnel {
        #[arg(value_enum)]
        state: OnOff,
        /// Over Dray's relay, or over your tailnet alone. Kept from last time
        /// when absent; changing it changes the address.
        #[arg(long, value_enum)]
        via: Option<Via>,
    },
}

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
pub enum Via {
    Relay,
    Tailscale,
}

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
pub enum OnOff {
    On,
    Off,
}

#[derive(Args)]
pub struct Tunnel {
    /// The port dray-serve listens on.
    #[arg(long, default_value_t = dray_proto::SERVE_PORT)]
    port: u16,
}

#[derive(Args)]
pub struct Run {
    /// Passed to dray-serve, such as --port.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<String>,
}

const LINUX: bool = cfg!(target_os = "linux");
const MAC: bool = cfg!(target_os = "macos");

/// Whether this machine may run a server of its own: Linux always, a Mac only
/// where no Dray app runs one on the same home. A `DRAY_HOME` of its own is
/// the way round that `serve.lock`'s refusal already names.
fn may_serve() -> Result<(), String> {
    if app_runs_this_home() {
        return Err("the Dray app runs this Mac's server".into());
    }
    // The Windows app starts its own at sign-in, on the same home; a second
    // would only lose `serve.lock` to it.
    if cfg!(windows) && app_updates_this_cli() {
        return Err("the Dray app runs this machine's server".into());
    }
    Ok(())
}

/// Whether the Dray app owns this Mac's server and CLI for the home this runs
/// on. A server on a `DRAY_HOME` of its own is set up and updated apart from it.
pub(crate) fn app_runs_this_home() -> bool {
    !own_home() && app_on_this_mac()
}

/// Whether the Dray app keeps this machine's `dray` for the home this runs on,
/// rewriting it on every launch.
pub(crate) fn app_updates_this_cli() -> bool {
    !own_home() && app_ships_this_cli()
}

fn own_home() -> bool {
    std::env::var_os("DRAY_HOME").is_some_and(|v| !v.is_empty())
}

/// Whether a Dray app here copies its own `dray` to ~/.local/bin: any Mac app,
/// and on Linux the AppImage or `.deb` binary the app records on launch
/// (cli.rs), on Windows its `.exe`, while that file is still there. Its server is the app's child on Linux, so this says
/// nothing about who serves. install.sh asks the same.
pub(crate) fn app_ships_this_cli() -> bool {
    if MAC {
        return app_on_this_mac();
    }
    let Some(home) = std::env::home_dir() else {
        return false;
    };
    std::fs::read(home.join(APPIMAGE_RECORD)).is_ok_and(|image| {
        #[cfg(unix)]
        let image = {
            use std::os::unix::ffi::OsStrExt;
            std::ffi::OsStr::from_bytes(&image).to_os_string()
        };
        #[cfg(not(unix))]
        let image = std::ffi::OsString::from(String::from_utf8_lossy(&image).into_owned());
        !image.is_empty() && Path::new(&image).is_file()
    })
}

/// Written by the Linux and Windows app on launch, naming the AppImage, `.deb`
/// binary or `.exe` it runs from.
const APPIMAGE_RECORD: &str = ".local/share/dray/appimage";

/// The app's login agent, which every launch installs, or its bundle, for one
/// installed and never opened. install.sh asks the same three paths.
pub(crate) fn app_on_this_mac() -> bool {
    if !MAC {
        return false;
    }
    let home = std::env::home_dir().unwrap_or_default();
    [
        home.join("Library/LaunchAgents/com.yogesh.dray.server.plist"),
        PathBuf::from("/Applications/Dray.app"),
        home.join("Applications/Dray.app"),
    ]
    .iter()
    .any(|p| p.exists())
}

const BAR: &str = "\x1b[90m│\x1b[0m";
const DIM: &str = "\x1b[2m";
const RESET: &str = "\x1b[0m";

struct Tool {
    id: &'static str,
    name: &'static str,
    bin: &'static str,
}

fn tools() -> Vec<Tool> {
    let mut tools = vec![
        Tool { id: "git", name: "git", bin: "git" },
        Tool { id: "gh", name: "GitHub CLI", bin: "gh" },
    ];
    tools.extend(dray_proto::AGENTS.iter().map(|a| Tool { id: a.id, name: a.name, bin: a.bin }));
    // A server's `dray browser` downloads its own Chromium; what it cannot
    // fetch is the system libraries that Chromium links against, nor ffmpeg
    // for `record`.
    if LINUX {
        tools.push(Tool { id: "browser", name: "Browser for agents", bin: "" });
        tools.push(Tool { id: "ffmpeg", name: "ffmpeg", bin: "ffmpeg" });
    }
    tools
}

fn present(tool: &Tool) -> bool {
    match tool.id {
        "browser" => browser_libs_present(),
        _ => find(tool.bin).is_some(),
    }
}

/// What headless Chromium links against and a fresh Ubuntu lacks, as `ldd`
/// reported it, each with the packages that carry it — the `t64` name first,
/// since noble and later renamed them and the old name became virtual, which
/// `apt-get install` refuses.
const BROWSER_LIBS: [(&str, &[&str]); 12] = [
    ("libnspr4.so", &["libnspr4"]),
    ("libnss3.so", &["libnss3"]),
    ("libatk-1.0.so.0", &["libatk1.0-0t64", "libatk1.0-0"]),
    ("libatk-bridge-2.0.so.0", &["libatk-bridge2.0-0t64", "libatk-bridge2.0-0"]),
    ("libatspi.so.0", &["libatspi2.0-0t64", "libatspi2.0-0"]),
    ("libXcomposite.so.1", &["libxcomposite1"]),
    ("libXdamage.so.1", &["libxdamage1"]),
    ("libXfixes.so.3", &["libxfixes3"]),
    ("libXrandr.so.2", &["libxrandr2"]),
    ("libgbm.so.1", &["libgbm1"]),
    ("libxkbcommon.so.0", &["libxkbcommon0"]),
    ("libasound.so.2", &["libasound2t64", "libasound2"]),
];

/// No library Chromium links against, but without fontconfig's config it
/// aborts on start, and without a font every page draws as boxes.
const FONT_PACKAGES: [&str; 3] = ["fontconfig", "fonts-liberation", "fonts-dejavu-core"];

fn browser_libs_present() -> bool {
    let Some(cache) = output("/sbin/ldconfig", &["-p"]) else { return false };
    Path::new("/etc/fonts/fonts.conf").is_file()
        && BROWSER_LIBS.iter().all(|(lib, _)| cache.contains(lib))
}

/// Installs each library's package as this machine's apt names it. Chosen in
/// the script, after `apt-get update`: a fresh image's lists are empty, so
/// asking apt-cache first finds nothing. Single-quote free, since `as_admin`
/// may wrap it in `sudo sh -c '…'`.
fn browser_script() -> String {
    let choose: String = BROWSER_LIBS
        .iter()
        .map(|(lib, packages)| {
            let candidates = packages.join(" ");
            format!(
                "p=; for c in {candidates}; do if apt-cache show $c >/dev/null 2>&1; then p=$c; break; fi; done; \
                 [ -n \"$p\" ] || {{ echo \"apt knows no package for {lib}\" >&2; exit 1; }}; pkgs=\"$pkgs $p\"; "
            )
        })
        .collect();
    format!(
        "apt-get update && pkgs=\"{}\" && {{ {choose}DEBIAN_FRONTEND=noninteractive apt-get install -y $pkgs; }}",
        FONT_PACKAGES.join(" ")
    )
}

/// Where vendor installers put a binary, reaching `PATH` only through
/// `.bashrc`: which this process never read, and nor does the login shell the
/// server falls back to, since Ubuntu's `.bashrc` stops for a non-interactive
/// shell. Grok, pi and OpenCode land in their own dirs, the rest in `~/.local/bin`.
const HOME_BIN_DIRS: [&str; 6] =
    [".local/bin", ".grok/bin", ".pi/agent/bin", ".opencode/bin", ".bun/bin", ".npm-global/bin"];

fn find(bin: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::home_dir();
    std::env::split_paths(&path)
        .chain(home.iter().flat_map(|h| HOME_BIN_DIRS.map(|d| h.join(d))))
        .flat_map(|dir| EXE_SUFFIXES.map(|suffix| dir.join(format!("{bin}{suffix}"))))
        .find(|p| p.metadata().is_ok_and(|m| m.is_file() && executable(&m)))
}

/// What a bare name is found under: itself, or on Windows the launchers npm
/// and the installers leave (`claude.exe`, `codex.cmd`). Never the bare name
/// there: npm leaves a `sh` script of that name beside the shim.
#[cfg(unix)]
const EXE_SUFFIXES: [&str; 1] = [""];
#[cfg(windows)]
const EXE_SUFFIXES: [&str; 2] = [".exe", ".cmd"];

#[cfg(unix)]
fn executable(meta: &std::fs::Metadata) -> bool {
    meta.permissions().mode() & 0o111 != 0
}

/// Windows has no execute bit; the suffix said it already.
#[cfg(windows)]
fn executable(_: &std::fs::Metadata) -> bool {
    true
}

pub fn setup(args: Install) -> Result<(), String> {
    let all = tools();
    if let Some(bad) = args.tools.iter().find(|n| !all.iter().any(|t| t.id == *n)) {
        let names: Vec<_> = all.iter().map(|t| t.id).collect();
        return Err(format!("unknown tool {bad}; pick from {}", names.join(", ")));
    }

    println!("\x1b[90m┌\x1b[0m  Dray setup");
    let (found, missing): (Vec<&Tool>, Vec<&Tool>) = all.iter().partition(|t| present(t));
    if !found.is_empty() {
        let names: Vec<_> = found.iter().map(|t| t.name).collect();
        done("Found", &names.join(", "));
    }

    let tty = open_tty();
    let picked: Vec<&Tool> = if missing.is_empty() || !args.tools.is_empty() {
        missing.into_iter().filter(|t| args.tools.iter().any(|n| n == t.id)).collect()
    } else if let Some(tty) = &tty {
        let items: Vec<(String, bool)> = missing
            .iter()
            .map(|t| match t.id {
                "git" => (format!("git {DIM}(Dray needs it){RESET}"), true),
                "browser" => (format!("Browser for agents {DIM}(system libraries for dray browser){RESET}"), false),
                "ffmpeg" => (format!("ffmpeg {DIM}(dray browser record){RESET}"), false),
                _ => (t.name.to_string(), false),
            })
            .collect();
        let on = multiselect(tty, "Install what is missing", &items)?;
        missing.into_iter().zip(on).filter_map(|(t, on)| on.then_some(t)).collect()
    } else {
        let names: Vec<_> = missing.iter().map(|t| t.id).collect();
        warn(&format!(
            "Not installed: {}\n{BAR}  {DIM}No terminal to ask in. Run dray server install, or name them with --tools{RESET}",
            names.join(", ")
        ));
        Vec::new()
    };

    let mut todo = Vec::new();
    for tool in picked {
        println!("{BAR}\n\x1b[36m●\x1b[0m  Installing {}", tool.name);
        match install(tool, tty.as_ref().map(|t| &t.input)) {
            Ok(()) if present(tool) => done(&format!("{} installed", tool.name), ""),
            Ok(()) => {
                crate::report::install_failed(tool.id, "not_found");
                warn(&format!("{} installed, but not where dray can see it yet", tool.name))
            }
            Err(Manual(command)) => {
                crate::report::install_failed(tool.id, "needs_admin");
                todo.push(command)
            }
            Err(NoInstaller(why)) => {
                crate::report::install_failed(tool.id, "no_installer");
                warn(&format!("{} did not install: {why}", tool.name))
            }
            Err(Failed(why)) => {
                crate::report::install_failed(tool.id, "installer_failed");
                warn(&format!("{} did not install: {why}", tool.name))
            }
        }
    }
    if !todo.is_empty() {
        warn(&format!("Run this yourself, it needs admin rights:\n{BAR}  {}", todo.join(&format!("\n{BAR}  "))));
    }

    let logins = logins_to_do();
    if !logins.is_empty() {
        done("Sign in where you have not yet", &logins.join(&format!("\n{BAR}  ")));
    }

    if may_serve().is_err() {
        println!("\x1b[90m└\x1b[0m  Done. The Dray app runs this {} server.", if MAC { "Mac's" } else { "machine's" });
        return Ok(());
    }
    // No SSH line to paste: the app adds a server over SSH with a Unix shell
    // on the other end, which Windows' OpenSSH does not give it.
    if cfg!(windows) {
        match windows_start() {
            Ok(note) => {
                done("Server running in the background", &note);
                println!("\x1b[90m└\x1b[0m  Done.");
                return Ok(());
            }
            Err(why) => {
                crate::report::noted("server_not_started");
                warn(&why);
                println!("\x1b[90m└\x1b[0m");
                return Err("the server is not running".into());
            }
        }
    }
    match service_start() {
        Ok(note) => done("Server running in the background", &note),
        // No line to paste: it would point the app at a server that is not
        // there. The reason is the error itself, `dray: …` being the line the
        // app's install dialog shows the reader.
        Err(why) if MAC => {
            crate::report::noted("server_not_started");
            warn(&why);
            println!("\x1b[90m└\x1b[0m");
            return Err("the server is not running".into());
        }
        Err(why) => {
            crate::report::noted("server_not_started");
            println!("\x1b[90m└\x1b[0m");
            return Err(why);
        }
    }
    println!("\x1b[90m└\x1b[0m  In the Dray app, Add server and paste:\n\n   {}\n{}", ssh_line(), private_note());
    // The app reaches a server over SSH, which a Mac ships switched off.
    if MAC && std::env::var_os("SSH_CONNECTION").is_none() {
        println!("   {DIM}Turn on Remote Login in System Settings, General, Sharing, for the app to reach this Mac.{RESET}\n");
    }
    Ok(())
}

fn done(title: &str, body: &str) {
    println!("{BAR}\n\x1b[32m◇\x1b[0m  {title}");
    if !body.is_empty() {
        println!("{BAR}  {body}");
    }
}

fn warn(body: &str) {
    println!("{BAR}\n\x1b[33m▲\x1b[0m  {body}");
}

enum InstallError {
    /// Needs admin rights this run does not have: the command to print.
    Manual(String),
    /// Nothing here installs it: where to get it.
    NoInstaller(String),
    Failed(String),
}
use InstallError::{Failed, Manual, NoInstaller};

fn install(tool: &Tool, tty: Option<&File>) -> Result<(), InstallError> {
    // The vendor scripts ask the odd question on /dev/tty; stdin under
    // `curl | sh` is the rest of the installer, which a child must not eat.
    let stdin = || tty.and_then(|t| t.try_clone().ok()).map_or(Stdio::null(), Stdio::from);
    let script = match tool.id {
        "git" => return install_git(stdin()),
        // The browser's two rows know apt's package names alone.
        "browser" | "ffmpeg" if find("apt-get").is_none() => {
            return Err(NoInstaller("this installs with apt alone; use your package manager".into()))
        }
        "browser" => return as_admin(&browser_script(), stdin()),
        "ffmpeg" => return apt("ffmpeg", stdin()),
        "gh" if LINUX => GH_LINUX.to_string(),
        "gh" if find("brew").is_some() => "brew install gh".to_string(),
        "gh" => return Err(NoInstaller("get it from https://cli.github.com".into())),
        id => match dray_proto::AGENTS.iter().find(|a| a.id == id) {
            Some(agent) => return install_agent(agent, stdin()),
            None => String::new(),
        },
    };
    sh(&script, stdin())
}

/// The vendor's own installer: `install.sh` through `sh`, and on Windows the
/// `install.ps1` it publishes there, since Claude Code's `install.sh` exits
/// under Git Bash. Where a vendor publishes none, its install page.
fn install_agent(agent: &dray_proto::Agent, stdin: Stdio) -> Result<(), InstallError> {
    if !cfg!(windows) {
        return sh(agent.install, stdin);
    }
    if agent.install_windows.is_empty() {
        return Err(NoInstaller(format!("no Windows installer; see {}", agent.docs)));
    }
    ran(Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", agent.install_windows])
        .stdin(stdin)
        .status())
}

fn sh(script: &str, stdin: Stdio) -> Result<(), InstallError> {
    ran(Command::new("sh").args(["-c", script]).stdin(stdin).status())
}

fn ran(status: std::io::Result<std::process::ExitStatus>) -> Result<(), InstallError> {
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(Failed(s.to_string())),
        Err(e) => Err(Failed(e.to_string())),
    }
}

/// Root runs it, passwordless sudo runs it under sudo, anyone else is handed
/// the command — a password prompt in the middle of an installer is easy to
/// miss and easy to fat-finger.
fn install_git(stdin: Stdio) -> Result<(), InstallError> {
    if cfg!(windows) {
        return Err(NoInstaller("get it from https://git-scm.com/downloads/win".into()));
    }
    if !LINUX {
        return Err(Manual("xcode-select --install".into()));
    }
    let Some((_, cmd)) = dray_proto::GIT_INSTALLS.iter().find(|(pm, _)| find(pm).is_some()) else {
        return Err(NoInstaller("no package manager this knows".into()));
    };
    as_admin(cmd, stdin)
}

fn apt(packages: &str, stdin: Stdio) -> Result<(), InstallError> {
    as_admin(&format!("apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y {packages}"), stdin)
}

fn as_admin(cmd: &str, stdin: Stdio) -> Result<(), InstallError> {
    if output("id", &["-u"]).as_deref() == Some("0") {
        sh(cmd, stdin)
    } else if Command::new("sudo").args(["-n", "true"]).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
        sh(&format!("sudo sh -c '{cmd}'"), stdin)
    } else {
        Err(Manual(format!("sudo sh -c '{cmd}'")))
    }
}

/// gh's own release tarball into ~/.local/bin, checked against the checksums
/// file published beside it. No package manager: a distro's gh is often years
/// old, and adding GitHub's apt repo wants root. The version comes off the
/// `/releases/latest` redirect, never the API's 60 reads an hour an address.
const GH_LINUX: &str = r#"set -eu
case $(uname -m) in x86_64|amd64) a=amd64 ;; aarch64|arm64) a=arm64 ;; *) echo "no gh build for $(uname -m)" >&2; exit 1 ;; esac
v=$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/cli/cli/releases/latest | sed -n 's#.*/tag/v##p')
[ -n "$v" ] || { echo "could not find the latest gh release" >&2; exit 1; }
n=gh_${v}_linux_$a
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
curl -fsSL "https://github.com/cli/cli/releases/download/v$v/$n.tar.gz" -o "$t/gh.tgz"
curl -fsSL "https://github.com/cli/cli/releases/download/v$v/gh_${v}_checksums.txt" -o "$t/sums"
[ "$(grep " $n.tar.gz\$" "$t/sums" | cut -d' ' -f1)" = "$(sha256sum "$t/gh.tgz" | cut -d' ' -f1)" ] || { echo "gh checksum mismatch" >&2; exit 1; }
tar -xzf "$t/gh.tgz" -C "$t"
mkdir -p "$HOME/.local/bin" && mv "$t/$n/bin/gh" "$HOME/.local/bin/gh"
"#;

/// Logins still to do, as commands. Asked where a CLI answers by exit code;
/// pi, fx, grok and opencode have no such question, so they are listed whenever present.
fn logins_to_do() -> Vec<String> {
    let signed_in = |bin: &PathBuf, args: &[&str]| {
        Command::new(bin).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .status().is_ok_and(|s| s.success())
    };
    let mut todo = Vec::new();
    for agent in &dray_proto::AGENTS {
        let Some(bin) = find(agent.bin) else { continue };
        // agy keeps its Google sign-in in a file, and has no status command.
        if agent.id == "antigravity" {
            let token = std::env::home_dir().map(|h| h.join(".gemini/antigravity-cli/antigravity-oauth-token"));
            if !token.is_some_and(|t| t.is_file()) {
                todo.push(agent.login.to_string());
            }
            continue;
        }
        let probe: &[&str] = match agent.id {
            "claude_code" => &["auth", "status"],
            "codex" => &["login", "status"],
            _ => &[],
        };
        if probe.is_empty() || !signed_in(&bin, probe) {
            // `agent.login` is bare `pi`, a TUI. A reader at a shell types the
            // provider themselves, so pi 1.5.1's shell command reads better.
            todo.push(if agent.id == "pi" && pi_shell_auth(&bin) {
                "pi auth login <provider>".into()
            } else {
                agent.login.to_string()
            });
        }
    }
    if find("gh").is_some_and(|gh| !signed_in(&gh, &["auth", "status"])) {
        todo.push("gh auth login".into());
    }
    todo
}

/// Whether this pi has `pi auth login`, which came in 1.5.1. `setup` leaves an
/// installed pi alone, so an older one is still here to be told about.
fn pi_shell_auth(bin: &PathBuf) -> bool {
    let Ok(out) = Command::new(bin).arg("--version").stdin(Stdio::null()).output() else { return false };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut parts = text.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u64>().ok());
    matches!((parts.next(), parts.next(), parts.next()), (Some(Some(a)), Some(Some(b)), Some(Some(c))) if (a, b, c) >= (1, 5, 1))
}

/// What the reader pastes into the app: the address they reached this machine
/// on, which sshd hands every session as the third word of `SSH_CONNECTION`.
fn ssh_line() -> String {
    let user = output("id", &["-un"]).unwrap_or_else(|| "root".into());
    let conn = std::env::var("SSH_CONNECTION").unwrap_or_default();
    ssh_line_for(&user, &conn).unwrap_or_else(|| {
        format!("ssh {user}@{}", output("hostname", &[]).unwrap_or_else(|| "this-machine".into()))
    })
}

fn ssh_line_for(user: &str, conn: &str) -> Option<String> {
    match conn.split_whitespace().collect::<Vec<_>>()[..] {
        [_, _, addr, "22"] => Some(format!("ssh {user}@{addr}")),
        [_, _, addr, port] => Some(format!("ssh -p {port} {user}@{addr}")),
        _ => None,
    }
}

/// A cloud VM behind NAT sees its private address, not the public one the
/// reader typed. Said rather than guessed at: only the reader knows.
fn private_note() -> String {
    let conn = std::env::var("SSH_CONNECTION").unwrap_or_default();
    let private = match conn.split_whitespace().nth(2).and_then(|a| a.parse().ok()) {
        Some(std::net::IpAddr::V4(ip)) => ip.is_private() || ip.is_loopback(),
        Some(std::net::IpAddr::V6(ip)) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
        None => true,
    };
    if private {
        format!("   {DIM}If you reached this machine on another address, use that one.{RESET}\n")
    } else {
        String::new()
    }
}

fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).stderr(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

pub fn serve(args: Run) -> Result<(), String> {
    may_serve()?;
    let bin = beside("dray-serve")?;
    #[cfg(unix)]
    {
        let err = Command::new(&bin).args(args.args).exec();
        Err(format!("could not run {}: {err}", bin.display()))
    }
    // No exec on Windows: wait on the server and leave with its code.
    #[cfg(windows)]
    {
        let status = Command::new(&bin)
            .args(args.args)
            .status()
            .map_err(|e| format!("could not run {}: {e}", bin.display()))?;
        std::process::exit(status.code().unwrap_or(1))
    }
}

fn beside(name: &str) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("could not find the running dray binary: {e}"))?;
    let bin = exe.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if bin.is_file() {
        Ok(bin)
    } else {
        Err(format!(
            "{} is missing. Reinstall: curl -fsSL {} | sh",
            bin.display(),
            super::INSTALLER_URL
        ))
    }
}

pub fn service(command: ServiceCommand) -> Result<(), String> {
    if MAC {
        return agent_service(command);
    }
    if cfg!(windows) {
        return windows_service(command);
    }
    if cfg!(target_os = "linux") {
        if !systemd_booted() {
            return detached_service(command);
        }
        find_user_manager();
    }
    match command {
        ServiceCommand::Start => {
            let note = service_start()?;
            println!("The server is running in the background.\n{note}");
        }
        ServiceCommand::Status => {
            if !systemctl(false, &["status", UNIT, "--no-pager"]) {
                return Err("the server is not running".into());
            }
            if let Some(url) = tunnel_address()? {
                println!("\n{}", connect_text(&url)?);
            }
        }
        ServiceCommand::Tunnel { state: OnOff::On, via } => tunnel_on(via)?,
        ServiceCommand::Tunnel { state: OnOff::Off, .. } => {
            tunnel_off()?;
            println!("The tunnel is down; the server is reachable over SSH alone.");
        }
        ServiceCommand::Uninstall => {
            remove_tunnel_unit()?;
            // `stop`, not `disable --now`: a unit stays loaded after its file
            // moved or went, and `disable` refuses one with no file.
            let stopped = systemctl(true, &["stop", UNIT]);
            // Where systemd loaded it from, which is not necessarily where
            // this environment's XDG_CONFIG_HOME would put it.
            let file = output("systemctl", &["--user", "show", UNIT, "--property=FragmentPath", "--value"])
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .unwrap_or(unit_path()?);
            if !file.exists() {
                let _ = systemctl(true, &["daemon-reload"]);
                println!("{}", if stopped { "Stopped the background server." } else { "No background server is installed." });
                return Ok(());
            }
            // The unit file stays until the server is stopped, or it would be
            // left running with nothing to manage it by.
            if !stopped || !systemctl(true, &["disable", UNIT]) {
                return Err("systemd would not stop the server; it is still installed".into());
            }
            std::fs::remove_file(&file).map_err(|e| format!("could not remove {}: {e}", file.display()))?;
            let _ = systemctl(true, &["daemon-reload"]);
            println!("Removed the background server.");
        }
    }
    Ok(())
}

const UNIT: &str = "dray.service";
const TUNNEL_UNIT: &str = "dray-tunnel.service";

fn unit_path() -> Result<PathBuf, String> {
    unit_file(UNIT)
}

fn unit_file(name: &str) -> Result<PathBuf, String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|h| h.join(".config")))
        .ok_or("could not resolve your home directory")?;
    Ok(config.join("systemd/user").join(name))
}

fn write_unit(file: &Path, unit: &str) -> Result<(), String> {
    std::fs::create_dir_all(file.parent().unwrap_or(file))
        .and_then(|()| std::fs::write(file, unit))
        .map_err(|e| format!("could not write {}: {e}", file.display()))
}

/// `%` is systemd's specifier character, so a literal one is doubled.
fn unit_escape(text: &str) -> String {
    text.replace('%', "%%")
}

/// The `PATH` a unit runs with: `bin`'s own dir first, then every agent dir
/// whether or not it exists yet, so one installed after the server starts is
/// found without rewriting the unit, then the reader's own.
fn unit_env_path(bin: &Path) -> Result<String, String> {
    let dir = bin.parent().unwrap_or(bin).display().to_string();
    let home = std::env::home_dir().ok_or("could not resolve your home directory")?;
    let homes: Vec<String> = HOME_BIN_DIRS.iter().map(|d| home.join(d).display().to_string()).collect();
    Ok(format!("{dir}:{}:{}", homes.join(":"), std::env::var("PATH").unwrap_or_default()))
}

/// Asks the running server to serve itself at its public address, and waits
/// for the address. The server remembers it, so it serves again whenever it
/// starts, boot included. Off until asked for: a public address is the
/// reader's call.
fn tunnel_on(via: Option<Via>) -> Result<(), String> {
    remove_tunnel_unit()?;
    // Where the app runs this Mac's server, that server is the one asked.
    if may_serve().is_ok() {
        service_start()?;
    }
    let tailscale = via.map(|v| v == Via::Tailscale);
    // The switch takes the old address down before it answers.
    set_remote_access(true, tailscale)?;
    // A first start provisions a certificate; measured well under a minute.
    for _ in 0..240 {
        if let Some(url) = tunnel_address()? {
            println!("{}", connect_text(&url)?);
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if tailscale == Some(true) {
        return Err("Tailscale is not ready here after 2 minutes. Sign in (sudo tailscale set --operator=$USER && sudo tailscale up), \
                    turn on HTTPS certificates for your tailnet (https://login.tailscale.com/admin/dns), \
                    and run this again."
            .into());
    }
    Err("the server has no public address after 2 minutes. See why: dray server status".into())
}

fn tunnel_off() -> Result<(), String> {
    remove_tunnel_unit()?;
    set_remote_access(false, None)
}

/// Asks the server whose home this is — `DRAY_HOME`'s socket, the same home
/// `tunnel-url` and `serve-token` are read from — unless `DRAY_ENDPOINT` names
/// one outright.
fn set_remote_access(on: bool, tailscale: Option<bool>) -> Result<(), String> {
    let endpoint = dray_proto::endpoint().ok_or("could not resolve your home directory")?;
    let request = dray_proto::Request::SetRemoteAccess(dray_proto::SetRemoteAccess { on, tailscale });
    match super::send_to(&endpoint, request)? {
        dray_proto::Response::RemoteAccess { .. } => Ok(()),
        dray_proto::Response::Error { message } => Err(message),
        other => Err(format!("unexpected answer from the server: {other:?}")),
    }
}

/// Takes away the `dray-tunnel.service` an older CLI wrote to run
/// cloudflared, if there is one. The server runs the tunnel itself now.
fn remove_tunnel_unit() -> Result<(), String> {
    if MAC {
        return Ok(());
    }
    let file = unit_file(TUNNEL_UNIT)?;
    // Separately, and judged by what is left running: `disable --now` can
    // refuse a unit whose file is already gone and still be running it. An
    // absent unit fails both and is not running, which is the answer wanted.
    let _ = systemctl(true, &["disable", TUNNEL_UNIT]);
    let _ = systemctl(true, &["stop", TUNNEL_UNIT]);
    if systemctl(true, &["is-active", "--quiet", TUNNEL_UNIT]) {
        return Err(format!("the old tunnel is still running. See: systemctl --user status {TUNNEL_UNIT}"));
    }
    if file.exists() {
        std::fs::remove_file(&file).map_err(|e| format!("could not remove {}: {e}", file.display()))?;
        let _ = systemctl(true, &["daemon-reload"]);
    }
    Ok(())
}

/// The Dray directory, `DRAY_HOME` where set, as the server reads it.
fn dray_home() -> Result<PathBuf, String> {
    std::env::var_os("DRAY_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|h| h.join(".dray")))
        .ok_or_else(|| "could not resolve your home directory".into())
}

/// The server's public address, while Remote access is on.
fn tunnel_address() -> Result<Option<String>, String> {
    let file = dray_home()?.join(dray_proto::TUNNEL_URL_FILE);
    Ok(std::fs::read_to_string(file).ok().map(|u| u.trim().to_string()).filter(|u| !u.is_empty()))
}

fn serve_token() -> Result<String, String> {
    std::fs::read_to_string(dray_home()?.join("serve-token"))
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "the server has no token yet; start it first: dray server start".into())
}

/// What the reader reads off a terminal: the address, and the line Add server
/// takes whole. The token is in that line, so it is printed to a terminal
/// alone — under systemd stdout is the journal.
fn connect_text(url: &str) -> Result<String, String> {
    use std::io::IsTerminal;
    let wss = url.replacen("https://", "wss://", 1);
    if !std::io::stdout().is_terminal() {
        return Ok(format!("Tunnel up: {wss}"));
    }
    Ok(format!(
        "Tunnel up: {wss}\n\nIn the Dray app, Settings, Servers, Add server, Use an address and token, \
         and paste this into Address:\n\n   {wss} {}\n\n{DIM}Anyone holding that line can use this server. \
         The address stays the same across restarts.{RESET}",
        serve_token()?
    ))
}

/// `dray tunnel`, which a `dray-tunnel.service` an older CLI wrote still
/// runs: asks the server to serve itself at its public address and exits.
/// Hidden from `--help`.
pub fn tunnel(_: Tunnel) -> Result<(), String> {
    set_remote_access(true, None)
}

fn systemctl(quiet: bool, args: &[&str]) -> bool {
    let out = || if quiet { Stdio::null() } else { Stdio::inherit() };
    Command::new("systemctl").arg("--user").args(args).stdout(out()).stderr(out())
        .status().is_ok_and(|s| s.success())
}

/// A systemd user unit, kept alive across logout and reboot by linger. Writes
/// the unit every time, so `PATH` follows wherever the reader last ran this
/// from, and never restarts a running server — that would kill its agents.
fn service_start() -> Result<String, String> {
    if MAC {
        return agent_start();
    }
    // Windows reaches here from `tunnel on`, which never had a systemd to
    // find; the fallbacks below are Linux's alone.
    if !cfg!(target_os = "linux") {
        return Err("No systemd user session here, so nothing can keep the server running. \
                    Start it yourself under tmux or nohup: dray server run"
            .into());
    }
    if !systemd_booted() {
        return detached_start();
    }
    find_user_manager();
    // Before the unit, not after: linger is what starts the user manager for
    // a login that came without one.
    let lingering = linger();
    if !wait_for_user_manager() {
        let user = output("id", &["-un"]).unwrap_or_default();
        return Err(if lingering {
            format!("systemd did not start your user services. See why: systemctl status user@{}", uid())
        } else {
            format!(
                "systemd runs your services only while you are logged in, and this login may not change that. \
                 Run sudo loginctl enable-linger {user} there, then try again."
            )
        });
    }
    let serve = beside("dray-serve")?;
    // Agents run in the server's cgroup, being its children, so under the
    // default `OOMPolicy=stop` the kernel killing one agent's compiler stopped
    // the server and every session (#708). `continue` costs that one process.
    let unit = format!(
        "[Unit]\nDescription=Dray server\n\n[Service]\nExecStart=\"{}\"\nEnvironment=\"PATH={}\"\n\
         Restart=on-failure\nRestartSec=2\nOOMPolicy=continue\n\n[Install]\nWantedBy=default.target\n",
        unit_escape(&serve.display().to_string()),
        unit_escape(&unit_env_path(&serve)?),
    );
    write_unit(&unit_path()?, &unit)?;

    let was_running = systemctl(true, &["is-active", UNIT]);
    if !systemctl(true, &["daemon-reload"]) || !systemctl(true, &["enable", "--now", UNIT]) {
        return Err(format!("systemd would not start the server. See: systemctl --user status {UNIT}"));
    }
    // A server that cannot bind exits at once, and `enable --now` has already
    // answered success by then.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    if !systemctl(true, &["is-active", UNIT]) {
        return Err("The server did not stay up. See why: journalctl --user -u dray -n 20".into());
    }

    let mut note = String::from("dray server status");
    if !lingering {
        let user = output("id", &["-un"]).unwrap_or_default();
        note += &format!(
            "\n{BAR}  It stops when you log out. To keep it running: sudo loginctl enable-linger {user}"
        );
    }
    if was_running {
        note += &already_running();
    }
    Ok(note)
}

fn already_running() -> String {
    format!(
        "\n{BAR}  It was already running. A newer dray-serve takes over on restart, \
         which stops running agents: {}",
        restart_command()
    )
}

/// `dray server` on Windows: the user's `Run` key in place of a unit, so the
/// server starts at each sign-in with no admin ([`dray_proto::login`]).
fn windows_service(command: ServiceCommand) -> Result<(), String> {
    match command {
        ServiceCommand::Start => {
            let note = windows_start()?;
            println!("The server is running in the background.\n{note}");
        }
        ServiceCommand::Status => {
            may_serve()?;
            let pid = windows_server_pid().ok_or("the server is not running")?;
            println!("The server is running, pid {pid}. Log: {}", dray_home()?.join("server.log").display());
            if let Some(url) = tunnel_address()? {
                println!("\n{}", connect_text(&url)?);
            }
        }
        ServiceCommand::Tunnel { state: OnOff::On, via } => tunnel_on(via)?,
        ServiceCommand::Tunnel { state: OnOff::Off, .. } => {
            tunnel_off()?;
            println!("The tunnel is down.");
        }
        ServiceCommand::Uninstall => {
            #[cfg(windows)]
            let installed = dray_proto::login::read(dray_proto::login::CLI_VALUE).is_some();
            #[cfg(not(windows))]
            let installed = false;
            // The tree, so the agents go with it, as systemd's stop takes them.
            let stopped = windows_server_pid()
                .map(|pid| Command::new("taskkill").args(["/T", "/F", "/PID", &pid]).output().is_ok_and(|o| o.status.success()))
                .unwrap_or(false);
            #[cfg(windows)]
            dray_proto::login::remove(dray_proto::login::CLI_VALUE)
                .map_err(|e| format!("could not remove the server from sign-in: {e}"))?;
            println!(
                "{}",
                match (installed, stopped) {
                    (true, _) => "Removed the background server.",
                    (false, true) => "Stopped the background server.",
                    (false, false) => "No background server is installed.",
                }
            );
        }
    }
    Ok(())
}

/// Starts `dray-serve` at every sign-in through the `Run` key, and now where
/// none runs. Headless `conhost`, since `dray-serve` is a console program and
/// would otherwise open a window at each sign-in; its own `--log`, since a
/// `Run` command has nowhere to send output. Rewritten every time, so it
/// follows wherever `dray` was last run from, and never restarts a running
/// server — that would stop its agents.
fn windows_start() -> Result<String, String> {
    may_serve()?;
    let serve = beside("dray-serve")?;
    let home = std::path::absolute(dray_home()?).map_err(|e| format!("could not resolve DRAY_HOME: {e}"))?;
    std::fs::create_dir_all(&home).map_err(|e| format!("could not create {}: {e}", home.display()))?;
    let log = home.join("server.log");
    let conhost = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32")
        .join("conhost.exe");
    let (serve, log, conhost) = (serve.display().to_string(), log.display().to_string(), conhost.display().to_string());
    let home_pair = format!("DRAY_HOME={}", home.display());
    let mut args = vec![conhost.as_str(), "--headless", serve.as_str(), "--log", log.as_str()];
    if own_home() {
        args.extend(["--env", home_pair.as_str()]);
    }
    #[cfg(windows)]
    dray_proto::login::write(dray_proto::login::CLI_VALUE, &dray_proto::login::command_line(&args))
        .map_err(|e| format!("could not start the server at sign-in: {e}"))?;

    let was_running = windows_server_pid().is_some();
    if !was_running {
        // Directly, not through `conhost --headless`, which exits at once when
        // started with no console handles to host.
        spawn_detached(&args[2..]).map_err(|e| format!("could not start the server: {e}"))?;
        // A server that cannot bind exits at once.
        std::thread::sleep(std::time::Duration::from_millis(2500));
        if windows_server_pid().is_none() {
            return Err(format!("The server did not stay up. See why: Get-Content -Tail 20 \"{log}\""));
        }
    }
    let mut note = format!("dray server status\n{BAR}  It starts again each time you sign in to Windows.");
    if was_running {
        note += &already_running();
    }
    Ok(note)
}

/// Starts `args` with no window, out of this terminal's process group and,
/// where the job allows it, out of an SSH session's job, which takes its
/// processes with it on disconnect. Inheriting no handle at all: `std`
/// spawns with every inheritable one, an SSH session's pipes among them
/// (through the shell that ran `dray`), and a server holding those would keep
/// the session from ever ending. The server writes to its `--log` instead.
#[cfg(windows)]
fn spawn_detached(args: &[&str]) -> std::io::Result<()> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, PROCESS_INFORMATION,
        STARTUPINFOW,
    };
    let mut line: Vec<u16> = dray_proto::login::command_line(args).encode_utf16().chain(Some(0)).collect();
    let mut tried = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB;
    loop {
        // SAFETY: zeroed structs of the documented size; `line` is a mutable
        // NUL-terminated buffer, as CreateProcessW requires.
        let made = unsafe {
            let mut startup: STARTUPINFOW = std::mem::zeroed();
            startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            let mut info: PROCESS_INFORMATION = std::mem::zeroed();
            let ok = CreateProcessW(
                std::ptr::null(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                tried,
                std::ptr::null(),
                std::ptr::null(),
                &startup,
                &mut info,
            );
            if ok != 0 {
                CloseHandle(info.hProcess);
                CloseHandle(info.hThread);
            }
            ok != 0
        };
        if made {
            return Ok(());
        }
        // A job that forbids breaking away refuses the flag; stay inside it.
        if tried & CREATE_BREAKAWAY_FROM_JOB != 0 {
            tried &= !CREATE_BREAKAWAY_FROM_JOB;
            continue;
        }
        return Err(std::io::Error::last_os_error());
    }
}

#[cfg(not(windows))]
fn spawn_detached(_: &[&str]) -> std::io::Result<()> {
    Err(std::io::Error::other("Windows alone"))
}

/// The pid `serve-port` names, while it still runs a `dray-serve`: the file
/// outlives a server that died, and its pid can be anything's by now.
fn windows_server_pid() -> Option<String> {
    let written = std::fs::read_to_string(dray_home().ok()?.join("serve-port")).ok()?;
    let pid = written.lines().nth(2)?.trim().to_string();
    pid.parse::<u32>().ok()?;
    let list = output("tasklist", &["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])?;
    list.to_ascii_lowercase().contains("\"dray-serve.exe\"").then_some(pid)
}

/// How the reader restarts the background server onto the `dray-serve` now on
/// disk, if one is installed.
pub fn installed_restart() -> Option<String> {
    #[cfg(windows)]
    return dray_proto::login::read(dray_proto::login::CLI_VALUE).map(|_| restart_command());
    #[allow(unreachable_code)]
    let installed = if MAC { agent_plist_path() } else { unit_path() }.is_ok_and(|p| p.exists());
    installed.then(restart_command)
}

/// On a Mac, a reload rather than `kickstart -k`, which restarts the job as
/// loaded and so would miss a plist `dray server start` rewrote since.
fn restart_command() -> String {
    if MAC {
        let plist = agent_plist_path().map(|p| sh_quote(&p.display().to_string())).unwrap_or_default();
        format!("launchctl bootout {} && launchctl bootstrap {} {plist}", agent_target(), agent_domain())
    } else if cfg!(windows) {
        "dray server stop; dray server start".into()
    } else {
        "systemctl --user restart dray".into()
    }
}

/// One shell word, for a path printed for the reader to paste: a home may
/// hold a space.
fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A Mac's background server: a LaunchAgent under a label of its own, so it
/// never touches the app's `com.yogesh.dray.server`. Modelled on the app's
/// launchd.rs.
const AGENT_LABEL: &str = "com.yogesh.dray-serve";

fn agent_plist_path() -> Result<PathBuf, String> {
    let home = std::env::home_dir().ok_or("could not resolve your home directory")?;
    Ok(home.join("Library/LaunchAgents").join(format!("{AGENT_LABEL}.plist")))
}

fn agent_domain() -> String {
    format!("gui/{}", output("id", &["-u"]).unwrap_or_default())
}

fn agent_target() -> String {
    format!("{}/{AGENT_LABEL}", agent_domain())
}

/// Status and output; a launchctl that cannot run reads as a failure.
fn launchctl(args: &[&str]) -> (bool, String) {
    match Command::new("/bin/launchctl").args(args).stdin(Stdio::null()).output() {
        Ok(out) => {
            let said = if out.status.success() { &out.stdout } else { &out.stderr };
            (out.status.success(), String::from_utf8_lossy(said).trim().to_string())
        }
        Err(e) => (false, e.to_string()),
    }
}

/// The job's pid, off `launchctl print`: `None` when it is not loaded, or is
/// loaded and not running.
fn agent_pid() -> Option<String> {
    let (ok, text) = launchctl(&["print", &agent_target()]);
    ok.then_some(())?;
    text.lines().find_map(|l| l.trim().strip_prefix("pid = ").map(str::to_string))
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `KeepAlive` on a failed exit alone, systemd's `Restart=on-failure`.
/// `Interactive` for the app's reason: agents run builds under it. launchd
/// starts it with an environment of its own, so `PATH` and `DRAY_HOME` ride
/// along.
fn agent_plist(serve: &Path, log: &Path, env: &[(&str, String)]) -> String {
    let pairs: String = env.iter().map(|(k, v)| format!("<key>{k}</key><string>{}</string>", xml_escape(v))).collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{AGENT_LABEL}</string>
  <key>ProgramArguments</key><array><string>{serve}</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>ProcessType</key><string>Interactive</string>
  <key>StandardOutPath</key><string>{log}</string>
  <key>StandardErrorPath</key><string>{log}</string>
  <key>EnvironmentVariables</key><dict>{pairs}</dict>
</dict>
</plist>
"#,
        serve = xml_escape(&serve.display().to_string()),
        log = xml_escape(&log.display().to_string()),
    )
}

/// Writes the plist every time, so `PATH` follows wherever the reader last
/// ran this from, and never restarts a running server. A `gui` domain job runs
/// only while its user is logged in at the Mac, so a headless one wants
/// automatic login.
fn agent_start() -> Result<String, String> {
    may_serve()?;
    let serve = beside("dray-serve")?;
    // Absolute, since launchd resolves the job's paths from `/`, not from here.
    let home = std::path::absolute(dray_home()?).map_err(|e| format!("could not resolve DRAY_HOME: {e}"))?;
    // 0700, which the server's orchestration socket insists on. launchd opens
    // the log in it before the server could make it.
    let mut dir = std::fs::DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    dir.mode(0o700);
    dir.create(&home)
        .map_err(|e| format!("could not create {}: {e}", home.display()))?;
    let log = home.join("server.log");
    let mut env = vec![("PATH", unit_env_path(&serve)?)];
    if std::env::var_os("DRAY_HOME").is_some_and(|v| !v.is_empty()) {
        env.push(("DRAY_HOME", home.display().to_string()));
    }
    let path = agent_plist_path()?;
    write_unit(&path, &agent_plist(&serve, &log, &env))?;

    let was_running = agent_pid().is_some();
    if !launchctl(&["print", &agent_target()]).0 {
        let (ok, said) = launchctl(&["bootstrap", &agent_domain(), &path.display().to_string()]);
        if !ok {
            return Err(format!(
                "launchd would not start the server: {said}\n{BAR}  It runs only while you are logged in at \
                 this Mac. Log in there or turn on automatic login, or run it yourself under tmux: dray server run"
            ));
        }
    }
    // A server that cannot bind exits at once, after bootstrap answered.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    if agent_pid().is_none() {
        return Err(format!("The server did not stay up. See why: tail -n 20 {}", log.display()));
    }
    let mut note = String::from("dray server status");
    if was_running {
        note += &already_running();
    }
    Ok(note)
}

/// `dray server` on a Mac. Uninstall is let through with the app present:
/// it is how a server set up before the app arrived hands over to it.
fn agent_service(command: ServiceCommand) -> Result<(), String> {
    match command {
        ServiceCommand::Start => {
            let note = agent_start()?;
            println!("The server is running in the background.\n{note}");
        }
        ServiceCommand::Status => {
            may_serve()?;
            let pid = agent_pid().ok_or("the server is not running")?;
            println!("The server is running, pid {pid}. Log: {}", dray_home()?.join("server.log").display());
            if let Some(url) = tunnel_address()? {
                println!("\n{}", connect_text(&url)?);
            }
        }
        ServiceCommand::Tunnel { state: OnOff::On, via } => tunnel_on(via)?,
        ServiceCommand::Tunnel { state: OnOff::Off, .. } => {
            tunnel_off()?;
            println!("The tunnel is down.");
        }
        ServiceCommand::Uninstall => {
            let path = agent_plist_path()?;
            let loaded = launchctl(&["print", &agent_target()]).0;
            if loaded && !launchctl(&["bootout", &agent_target()]).0 {
                return Err("launchd would not stop the server; it is still installed".into());
            }
            if !path.exists() {
                println!("{}", if loaded { "Stopped the background server." } else { "No background server is installed." });
                return Ok(());
            }
            std::fs::remove_file(&path).map_err(|e| format!("could not remove {}: {e}", path.display()))?;
            println!("Removed the background server.");
        }
    }
    Ok(())
}

/// Without linger, systemd stops a user's services at their last logout and
/// starts none at boot.
fn linger() -> bool {
    let user = output("id", &["-un"]).unwrap_or_default();
    let on = || output("loginctl", &["show-user", &user, "--property=Linger", "--value"]).as_deref() == Some("yes");
    let quiet = |cmd: &mut Command| cmd.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    on() || quiet(Command::new("loginctl").args(["enable-linger", &user]))
        || quiet(Command::new("sudo").args(["-n", "loginctl", "enable-linger", &user]))
}

fn uid() -> String {
    output("id", &["-u"]).unwrap_or_default()
}

/// Whether systemd is PID 1, asked the way `sd_booted` asks.
fn systemd_booted() -> bool {
    Path::new("/run/systemd/system").is_dir()
}

/// Points `systemctl --user` at this user's manager where the login did not
/// say where it is. A non-interactive SSH login can arrive with no logind
/// session (a Pi on Ubuntu 25.10 did), so no `XDG_RUNTIME_DIR`, and systemctl
/// failed there as if the machine had no systemd at all.
fn find_user_manager() {
    let runtime = match std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => {
            let dir = PathBuf::from(format!("/run/user/{}", uid()));
            std::env::set_var("XDG_RUNTIME_DIR", &dir);
            dir
        }
    };
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none_or(|a| a.is_empty()) {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}", runtime.join("bus").display()));
    }
}

/// Whether the user manager answers, given the few seconds one that linger
/// just started takes to come up.
fn wait_for_user_manager() -> bool {
    for _ in 0..40 {
        if systemctl(true, &["show-environment"]) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    false
}

/// The background server where systemd is not there to run one: started
/// detached, writing to `server.log`, with nothing to bring it back after a
/// reboot. Never restarts a running server — that would kill its agents.
fn detached_start() -> Result<String, String> {
    let serve = beside("dray-serve")?;
    let home = dray_home()?;
    std::fs::create_dir_all(&home).map_err(|e| format!("could not create {}: {e}", home.display()))?;
    let log = home.join("server.log");
    let again = format!("\n{BAR}  No systemd here, so it will not come back after a reboot. Start it again then: dray server start");
    if let Some(pid) = detached_pid() {
        return Ok(format!("dray server status{again}\n{BAR}  It was already running, as pid {pid}."));
    }
    let open = || OpenOptions::new().create(true).append(true).open(&log);
    let (out, err) = open()
        .and_then(|f| Ok((f.try_clone()?, f)))
        .map_err(|e| format!("could not open {}: {e}", log.display()))?;
    let mut command = Command::new(&serve);
    command
        .env("PATH", unit_env_path(&serve)?)
        .env(dray_proto::SELF_RESTART_ENV, "1")
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err);
    // Its own process group, so neither a terminal hanging up nor Ctrl-C in
    // the shell that ran this reaches it.
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().map_err(|e| format!("could not start {}: {e}", serve.display()))?;
    // Up once it writes its pid under its port, after binding; a server that
    // cannot bind exits first.
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if detached_pid() == Some(child.id()) {
            return Ok(format!("dray server status{again}"));
        }
        if child.try_wait().is_ok_and(|s| s.is_some()) {
            break;
        }
    }
    Err(format!("The server did not stay up. See why: tail -n 20 {}", sh_quote(&log.display().to_string())))
}

/// The pid `serve-port` names, while a `dray-serve` still runs under it: the
/// file outlives a server that died, and its pid can be anything's by now.
fn detached_pid() -> Option<u32> {
    let written = std::fs::read_to_string(dray_home().ok()?.join("serve-port")).ok()?;
    let pid: u32 = written.lines().nth(2)?.trim().parse().ok()?;
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    (name.trim() == "dray-serve").then_some(pid)
}

/// `dray server` on a Linux with no systemd: a detached server, found by its
/// pid, since nothing else keeps track of it.
fn detached_service(command: ServiceCommand) -> Result<(), String> {
    match command {
        ServiceCommand::Start => {
            let note = detached_start()?;
            println!("The server is running in the background.\n{note}");
        }
        ServiceCommand::Status => {
            let pid = detached_pid().ok_or("the server is not running")?;
            println!("The server is running, as pid {pid}. No systemd here, so it will not come back after a reboot.");
            if let Some(url) = tunnel_address()? {
                println!("\n{}", connect_text(&url)?);
            }
        }
        ServiceCommand::Tunnel { state: OnOff::On, via } => tunnel_on(via)?,
        ServiceCommand::Tunnel { state: OnOff::Off, .. } => {
            tunnel_off()?;
            println!("The tunnel is down; the server is reachable over SSH alone.");
        }
        ServiceCommand::Uninstall => {
            let Some(pid) = detached_pid() else {
                println!("No background server is running.");
                return Ok(());
            };
            let stopped = Command::new("kill").args(["-TERM", &pid.to_string()]).status().is_ok_and(|s| s.success());
            if !stopped {
                return Err(format!("could not stop the server, pid {pid}"));
            }
            println!("Stopped the background server.");
        }
    }
    Ok(())
}

/// The terminal itself, apart from stdin, which under `curl | sh` is the
/// installer. One file on Unix; Windows' console is two, `CONIN$` and
/// `CONOUT$`, since neither end of it can do the other's job.
struct Tty {
    input: File,
    output: File,
}

fn open_tty() -> Option<Tty> {
    let open = |path: &str| OpenOptions::new().read(true).write(true).open(path).ok();
    if cfg!(windows) {
        return Some(Tty { input: open("CONIN$")?, output: open("CONOUT$")? });
    }
    let tty = open("/dev/tty")?;
    Some(Tty { output: tty.try_clone().ok()?, input: tty })
}

/// The terminal in raw mode for as long as this lives: keys one at a time,
/// unechoed. Put back on every way out, panics included, or the reader's
/// shell is left with no echo.
struct RawTerminal<'a> {
    tty: &'a Tty,
    #[cfg(unix)]
    saved: String,
    #[cfg(windows)]
    saved: (u32, u32, u32),
}

#[cfg(unix)]
fn stty(tty: &File, args: &[&str]) -> Option<String> {
    let out = Command::new("stty").args(args).stdin(tty.try_clone().ok()?).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(unix)]
impl<'a> RawTerminal<'a> {
    fn enter(tty: &'a Tty) -> Result<Self, String> {
        let saved = stty(&tty.input, &["-g"]).ok_or("could not read the terminal's settings")?;
        stty(&tty.input, &["raw", "-echo"]).ok_or("could not set up the terminal")?;
        Ok(Self { tty, saved })
    }

    fn restore(&self) {
        stty(&self.tty.input, &[self.saved.as_str()]);
    }
}

/// Windows' console has no `stty`: line input and echo come off the input
/// handle's mode, and virtual terminal input makes an arrow the same three
/// bytes a Unix terminal sends. Ctrl-C arrives as a byte too, with processed
/// input off, so the picker cancels on it as it does elsewhere. Output goes
/// to `CONOUT$` as bytes, read in the console's code page, so that is UTF-8
/// while the picker draws, or `│` lands as `Γöé`.
#[cfg(windows)]
impl<'a> RawTerminal<'a> {
    fn enter(tty: &'a Tty) -> Result<Self, String> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Console::{
            GetConsoleMode, GetConsoleOutputCP, SetConsoleMode, SetConsoleOutputCP, ENABLE_ECHO_INPUT,
            ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, ENABLE_VIRTUAL_TERMINAL_INPUT,
            ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        };
        const CP_UTF8: u32 = 65001;
        let (input, output) = (tty.input.as_raw_handle(), tty.output.as_raw_handle());
        let (mut i, mut o) = (0, 0);
        if unsafe { GetConsoleMode(input, &mut i) } == 0 || unsafe { GetConsoleMode(output, &mut o) } == 0 {
            return Err("could not read the terminal's settings".into());
        }
        let this = Self { tty, saved: (i, o, unsafe { GetConsoleOutputCP() }) };
        let raw = (i & !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_PROCESSED_INPUT)) | ENABLE_VIRTUAL_TERMINAL_INPUT;
        if unsafe { SetConsoleMode(input, raw) } == 0
            || unsafe { SetConsoleMode(output, o | ENABLE_VIRTUAL_TERMINAL_PROCESSING) } == 0
            || unsafe { SetConsoleOutputCP(CP_UTF8) } == 0
        {
            return Err("could not set up the terminal".into());
        }
        Ok(this)
    }

    fn restore(&self) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Console::{SetConsoleMode, SetConsoleOutputCP};
        unsafe {
            SetConsoleMode(self.tty.input.as_raw_handle(), self.saved.0);
            SetConsoleMode(self.tty.output.as_raw_handle(), self.saved.1);
            SetConsoleOutputCP(self.saved.2);
        }
    }
}

impl Drop for RawTerminal<'_> {
    fn drop(&mut self) {
        let _ = write!(&self.tty.output, "\x1b[?25h");
        self.restore();
    }
}

/// A checklist in the `npx skills` style, read off the terminal rather than
/// stdin, which under `curl | sh` is the installer itself. Arrows move, space
/// ticks, enter confirms; ctrl-c cancels.
fn multiselect(tty: &Tty, title: &str, items: &[(String, bool)]) -> Result<Vec<bool>, String> {
    let _raw = RawTerminal::enter(tty)?;
    let (mut out, mut input) = (&tty.output, &tty.input);

    let mut on: Vec<bool> = items.iter().map(|(_, on)| *on).collect();
    let mut at = 0;
    let mut first = true;
    let picked = loop {
        let mut frame = String::new();
        if !first {
            frame += &format!("\x1b[{}A\r\x1b[J", items.len() + 2);
        }
        first = false;
        frame += &format!("\x1b[?25l{BAR}\r\n\x1b[36m◆\x1b[0m  {title} {DIM}(space to pick, enter to install){RESET}\r\n");
        for (i, (label, _)) in items.iter().enumerate() {
            let mark = match (on[i], i == at) {
                (true, _) => "\x1b[32m◼\x1b[0m",
                (false, true) => "\x1b[36m◻\x1b[0m",
                (false, false) => "\x1b[2m◻\x1b[0m",
            };
            let text = if i == at { label.clone() } else { format!("{DIM}{label}{RESET}") };
            frame += &format!("\x1b[36m│\x1b[0m  {mark} {text}\r\n");
        }
        frame += "\x1b[36m└\x1b[0m\r\n";
        out.write_all(frame.as_bytes()).map_err(|e| e.to_string())?;

        let mut key = [0u8; 3];
        let mut n = input.read(&mut key).map_err(|e| e.to_string())?;
        // Over SSH an arrow's three bytes can arrive in two reads. Read on only
        // while what came is still the start of one, so a lone Escape does
        // not swallow the next key.
        while matches!(&key[..n], [0x1b] | [0x1b, b'[']) {
            match input.read(&mut key[n..]).map_err(|e| e.to_string())? {
                0 => break,
                more => n += more,
            }
        }
        if key[..n].contains(&0x03) {
            break None;
        }
        match &key[..n] {
            b"\x1b[A" | b"k" => at = (at + items.len() - 1) % items.len(),
            b"\x1b[B" | b"j" => at = (at + 1) % items.len(),
            b" " => on[at] = !on[at],
            b"\r" | b"\n" => break Some(on),
            b"\x03" | b"q" => break None,
            _ => {}
        }
    };

    // Collapse to the clack-style summary line, as the prompt answered.
    let summary: Vec<&str> = match &picked {
        Some(on) => items.iter().zip(on).filter(|(_, on)| **on).map(|((l, _), _)| l.as_str()).collect(),
        None => vec!["cancelled"],
    };
    let summary = if summary.is_empty() { "nothing".to_string() } else { summary.join(", ") };
    let head = if picked.is_some() { "\x1b[32m◇\x1b[0m" } else { "\x1b[31m■\x1b[0m" };
    let _ = write!(out, "\x1b[{}A\r\x1b[J{BAR}\r\n{head}  {title}\r\n{BAR}  {DIM}{summary}{RESET}\r\n", items.len() + 2);
    picked.ok_or_else(|| "cancelled".to_string())
}

#[cfg(test)]
mod tests {
    use super::ssh_line_for;

    /// Runs the browser script against a fake apt that knows only the old
    /// spellings plus `libasound2t64`, and reads back what it installed.
    #[test]
    #[cfg(unix)]
    fn browser_script_picks_names_after_updating() {
        use std::os::unix::fs::PermissionsExt;
        let script = super::browser_script();
        assert!(!script.contains('\''), "as_admin wraps it in single quotes");
        let dir = std::env::temp_dir().join(format!("dray-apt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        let stub = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        // Lists are empty until `update` has run, the way a fresh image's are.
        stub("apt-get", &format!("[ \"$1\" = update ] && touch {0}/updated; echo \"$@\" >> {0}/log", dir.display()));
        stub(
            "apt-cache",
            &format!("[ -e {}/updated ] || exit 100; case $2 in libasound2t64) exit 0;; *t64) exit 100;; esac", dir.display()),
        );
        let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
        let ok = std::process::Command::new("sh").args(["-c", &script]).env("PATH", path).status().unwrap();
        let installed = std::fs::read_to_string(&log).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert!(ok.success(), "{installed}");
        let install = installed.lines().last().unwrap();
        assert!(install.starts_with("install -y fontconfig"), "{install}");
        assert!(install.contains(" libatk1.0-0 ") && install.contains(" libasound2t64"), "{install}");
    }

    #[test]
    #[cfg(unix)]
    fn a_quoted_path_reaches_sh_as_one_word() {
        let path = "/Users/a b'c/x.plist";
        let out = std::process::Command::new("sh")
            .args(["-c", &format!("printf '[%s]' {}", super::sh_quote(path))])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), format!("[{path}]"));
    }

    #[test]
    fn the_ssh_line_names_the_address_and_port_the_reader_used() {
        let at = |conn| ssh_line_for("ana", conn);
        assert_eq!(at("203.0.113.9 51234 198.51.100.7 22").as_deref(), Some("ssh ana@198.51.100.7"));
        assert_eq!(at("203.0.113.9 51234 198.51.100.7 2222").as_deref(), Some("ssh -p 2222 ana@198.51.100.7"));
        assert_eq!(at("2001:db8::1 51234 2001:db8::7 22").as_deref(), Some("ssh ana@2001:db8::7"));
        assert_eq!(at(""), None);
    }
}
