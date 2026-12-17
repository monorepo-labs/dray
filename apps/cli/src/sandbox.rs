//! `dray sandbox`: what Settings › Sandboxes does, for an agent (#2015) —
//! the provider's key, the sign-ins a base carries, and each project's base:
//! its setup, detecting it again, building it and reading how each app did.
//! The server answers with the page's own JSON; this file only prints it.

use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use clap::{Args, Subcommand};
use dray_proto::{Request, Response, SandboxAppChange, SandboxCall, SandboxEnvChange, SandboxRequest, SandboxSetupChange};
use serde_json::Value;

use crate::{send, unexpected};

#[derive(Args)]
pub struct Sandbox {
    /// The account to act on where the server holds several: its id, its
    /// name or its label, as `dray sandbox ls` prints them. None is the only one.
    #[arg(long, global = true, value_name = "ACCOUNT")]
    account: Option<String>,
    #[command(subcommand)]
    command: SandboxCommand,
}

#[derive(Subcommand)]
pub enum SandboxCommand {
    /// Every account and whether it is connected, the sign-ins its bases
    /// carry, and every project's base on it.
    Ls,
    /// Connect a provider with its API key. The key is read from --key-file or
    /// stdin, never an argument: ask the user for it with `dray secret request`.
    #[command(after_help = "dray sandbox connect boat --key-file \"$path\"\n\
                            dray sandbox connect instabox --key-file \"$path\"\n\
                            dray sandbox connect boat --add --key-file \"$path\"\n\
                            dray sandbox connect boat --account boat-1a2b3c4d --key-file \"$path\"")]
    Connect(Connect),
    /// Forget an account's key. Its sandboxes and bases stay in the account.
    Disconnect(Provider),
    /// The logins every base carries, signed in once on the sign-ins sandbox.
    #[command(subcommand, arg_required_else_help = true)]
    Signin(SigninCommand),
    /// A project's base: the sandbox tasks start from, with the project
    /// installed and built.
    #[command(subcommand, arg_required_else_help = true)]
    Base(BaseCommand),
    /// Sandbox providers plugged in as adapters: a folder holding
    /// adapter.json and the program answering it. The guide to writing one
    /// is docs/sandbox-adapters.md in Dray's repo.
    #[command(subcommand, arg_required_else_help = true)]
    Adapter(AdapterCommand),
}

#[derive(Subcommand)]
pub enum AdapterCommand {
    /// Install an adapter on the server, replacing one with the same id. Then
    /// `dray sandbox connect <id>` connects it with its key.
    #[command(after_help = "dray sandbox adapter add ./cubicle\n\
                            dray sandbox adapter add https://github.com/acme/dray-cubicle.git")]
    Add(AdapterSource),
    /// The adapters installed on the server.
    Ls,
    /// Take an adapter out. Disconnect its account first.
    Rm(AdapterId),
}

#[derive(Args)]
pub struct AdapterSource {
    /// A folder holding adapter.json, or a git URL of one.
    source: String,
}

#[derive(Args)]
pub struct AdapterId {
    /// The adapter's id, as `ls` prints it.
    id: String,
}

#[derive(Args)]
pub struct Provider {
    #[arg(help = provider_help())]
    provider: String,
}

#[derive(Args)]
pub struct Connect {
    #[arg(help = provider_help())]
    provider: String,
    /// A file holding the key, such as the one `dray secret request` saves.
    /// Without it the key is read from stdin.
    #[arg(long, value_name = "PATH")]
    key_file: Option<PathBuf>,
    /// Keep the key as another account on the provider, beside those held.
    #[arg(long)]
    add: bool,
}

#[derive(Subcommand)]
pub enum SigninCommand {
    /// What the sign-ins sandbox is signed in to.
    Ls,
    /// Sign in an agent or GitHub on the sign-ins sandbox: claude, codex, gh,
    /// grok, fx, pi, opencode or antigravity. Prints the page the user must
    /// open, then waits for them, or stops where the page hands back a code.
    Add(Agent),
    /// Give the sign-in the code its page showed the user, from --file or stdin.
    Code(CodeArgs),
    /// Call off the sign-in under way.
    Cancel,
}

#[derive(Args)]
pub struct Agent {
    /// claude, codex, gh, grok, fx, pi, opencode or antigravity.
    agent: String,
}

#[derive(Args)]
pub struct CodeArgs {
    /// A file holding the code. Without it the code is read from stdin.
    #[arg(long, value_name = "PATH")]
    file: Option<PathBuf>,
}

#[derive(Subcommand)]
pub enum BaseCommand {
    /// Every project's base and where it stands.
    Ls,
    /// One base whole: its setup, env names, apps and its last build, each
    /// failed app with its error.
    Show(Repo),
    /// Read the project's setup off a checkout on this machine, else GitHub,
    /// and print it. --save fills what the base's setup leaves empty.
    Detect(Detect),
    /// Change the base's setup; whatever is not named stays. A base with no
    /// setup starts from what detection finds.
    #[command(after_help = "dray sandbox base set acme/app --install \"sudo apt-get install -y libpq-dev && pnpm install\"\n\
                            dray sandbox base set acme/app --app apps/api --build \"cargo build\" --on\n\
                            dray sandbox base set acme/app --env-file \"$path\"")]
    Set(Set),
    /// Build the base, then follow it and print how each app did. A build
    /// takes from minutes to most of an hour: --no-wait starts it and returns,
    /// and `wait` follows it.
    Build(Build),
    /// Follow a build under way and print how each app did.
    Wait(Wait),
    /// Call off a build under way and delete its sandbox.
    Cancel(Repo),
    /// The full output of the step the last build failed on.
    Log(Log),
    /// Delete the base, its saved snapshot and its setup.
    Rm(Repo),
}

#[derive(Args)]
pub struct Repo {
    /// The project's GitHub repo, owner/name.
    repo: String,
    /// Print the server's JSON instead.
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct Log {
    /// The project's GitHub repo, owner/name.
    repo: String,
    /// A failed app's log, by its path in the repo, rather than the first
    /// failed step's.
    #[arg(long, value_name = "PATH")]
    app: Option<String>,
}

#[derive(Args)]
pub struct Detect {
    /// The project's GitHub repo, owner/name.
    repo: String,
    /// Fill what the base's setup leaves empty with it, and save.
    #[arg(long)]
    save: bool,
    /// Print the server's JSON instead.
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct Set {
    /// The project's GitHub repo, owner/name.
    repo: String,
    /// The branch a build clones; empty for the repo's default.
    #[arg(long)]
    branch: Option<String>,
    /// What the build runs on, as `ls` shows it: "Node 22 · pnpm 10 · Rust".
    #[arg(long)]
    runtime: Option<String>,
    /// The install command, run once in the repo before the apps build.
    #[arg(long)]
    install: Option<String>,
    /// The app the flags below change, by its path in the repo; one the setup
    /// lacks is added.
    #[arg(long, value_name = "PATH")]
    app: Option<String>,
    /// What to call the app.
    #[arg(long, requires = "app")]
    name: Option<String>,
    /// The app's build command, run from the repo's root.
    #[arg(long, requires = "app")]
    build: Option<String>,
    /// The app's test command, run from the repo's root.
    #[arg(long, requires = "app")]
    test: Option<String>,
    /// Build and test the app in the base.
    #[arg(long, requires = "app", conflicts_with = "off")]
    on: bool,
    /// Leave the app out of the base's builds.
    #[arg(long, requires = "app")]
    off: bool,
    /// Take the app out of the setup.
    #[arg(long, requires = "app")]
    rm_app: bool,
    /// A dotenv file of env vars to set, `-` for stdin. Values never go in
    /// arguments: save them with `dray secret request` and pass its file.
    #[arg(long, value_name = "PATH")]
    env_file: Option<PathBuf>,
    /// An env var to drop.
    #[arg(long, value_name = "NAME")]
    rm_env: Vec<String>,
}

#[derive(Args)]
pub struct Build {
    /// The project's GitHub repo, owner/name.
    repo: String,
    /// Build from the sign-ins rather than on the base there is.
    #[arg(long)]
    fresh: bool,
    /// Start the build and return.
    #[arg(long)]
    no_wait: bool,
}

#[derive(Args)]
pub struct Wait {
    /// The project's GitHub repo, owner/name.
    repo: String,
    /// Stop following after this many minutes, the build going on.
    #[arg(long, value_name = "MINUTES")]
    max_minutes: Option<u64>,
}

/// "The provider: boat, instabox, agent37 or e2b", off the list the app's
/// own is pinned to, so a provider the app gains is named here too.
fn provider_help() -> String {
    let ids: Vec<&str> = dray_proto::SANDBOX_PROVIDERS.iter().map(|p| p.id).collect();
    match ids.split_last() {
        Some((last, [])) => format!("The provider: {last}, or an adapter's id"),
        Some((last, rest)) => format!("The provider: {}, {last}, or an adapter's id", rest.join(", ")),
        None => "The provider".into(),
    }
}

/// `dray sandbox …`.
pub fn run(sandbox: Sandbox) -> Result<(), String> {
    let on = On(sandbox.account.map(|a| a.trim().to_string()).filter(|a| !a.is_empty()));
    match sandbox.command {
        SandboxCommand::Ls => {
            let status = on.ask(SandboxRequest::Status)?;
            if status["accounts"].is_array() {
                print_accounts(&status, on.0.is_some(), |a| [sign_in_lines(&a["signIns"], &a.hint), base_lines(&a["bases"], &a.hint)].concat());
                if on.0.is_none() && !none_held(&status) {
                    print_unconnected(&status);
                }
                return Ok(());
            }
            print_providers(&status);
            print_lines(sign_in_lines(&status["signIns"], ""));
            print_lines(base_lines(&status["bases"], ""));
            Ok(())
        }
        SandboxCommand::Connect(c) => {
            if c.add && on.0.is_some() {
                return Err("--add keeps the key as a new account; --account names one held. Pass one of them.".into());
            }
            let key = read_secret(c.key_file, "key")?;
            let account = on.ask(SandboxRequest::Connect { provider: c.provider.clone(), key, add: c.add })?;
            let name = text(&account["label"]).unwrap_or(c.provider);
            // An account's id is worth saying only once it shares its provider.
            let id = text(&account["id"]).filter(|_| name.contains(" · ")).map(|id| format!(" (--account {id})")).unwrap_or_default();
            match text(&account["login"]) {
                Some(login) => eprintln!("Connected {name} as {login}{id}."),
                None => eprintln!("Connected {name}{id}."),
            }
            Ok(())
        }
        SandboxCommand::Disconnect(p) => {
            let gone = on.ask(SandboxRequest::Disconnect { provider: p.provider.clone() })?;
            let name = text(&gone["label"]).unwrap_or(p.provider);
            eprintln!("Disconnected {name}. Its sandboxes and bases stay in the account.");
            Ok(())
        }
        SandboxCommand::Signin(SigninCommand::Ls) => {
            let status = on.ask(SandboxRequest::Status)?;
            // Under the account they belong to, as the app draws them: a lone
            // Instabox's read as Boat's when they stood alone.
            match status["accounts"].is_array() {
                true => print_accounts(&status, on.0.is_some(), |a| sign_in_lines(&a["signIns"], &a.hint)),
                false => print_lines(sign_in_lines(&status["signIns"], &on.flag())),
            }
            Ok(())
        }
        SandboxCommand::Signin(SigninCommand::Add(a)) => sign_in(&on, a.agent),
        SandboxCommand::Signin(SigninCommand::Code(c)) => {
            let code = read_secret(c.file, "code")?;
            on.ask(SandboxRequest::SignInCode { code })?;
            eprintln!("Code sent. `dray sandbox signin ls{}` shows when the sign-in lands.", on.flag());
            Ok(())
        }
        SandboxCommand::Signin(SigninCommand::Cancel) => {
            on.ask(SandboxRequest::SignInCancel)?;
            eprintln!("Called off.");
            Ok(())
        }
        SandboxCommand::Base(command) => base(&on, command),
        SandboxCommand::Adapter(command) => adapter(&on, command),
    }
}

fn adapter(on: &On, command: AdapterCommand) -> Result<(), String> {
    match command {
        AdapterCommand::Add(a) => {
            // A folder is copied by the server, which reads this machine's
            // disk: the socket is local, so its path is this one's.
            let git = a.source.starts_with("https://") || a.source.starts_with("git@") || a.source.ends_with(".git");
            let source = if git {
                a.source
            } else {
                std::fs::canonicalize(&a.source).map_err(|e| format!("could not read {}: {e}", a.source))?.display().to_string()
            };
            let added = on.ask(SandboxRequest::AdapterAdd { source })?;
            let id = text(&added["id"]).unwrap_or_default();
            let name = text(&added["name"]).unwrap_or_else(|| id.clone());
            eprintln!("Added {name}. `dray sandbox connect {id} --key-file <path>` connects it with its key.");
            Ok(())
        }
        AdapterCommand::Ls => {
            let all = on.ask(SandboxRequest::AdapterList)?;
            let all = all.as_array().cloned().unwrap_or_default();
            if all.is_empty() {
                eprintln!("No adapters installed. `dray sandbox adapter add <folder or git url>` installs one.");
            }
            for a in all {
                let id = text(&a["id"]).unwrap_or_default();
                let name = text(&a["name"]).unwrap_or_default();
                let version = text(&a["version"]).map(|v| format!(" {v}")).unwrap_or_default();
                let commands = list(&a["commands"]);
                let extra = if commands.is_empty() { String::new() } else { format!("  ({})", commands.join(", ")) };
                println!("{id}  {name}{version}{extra}");
            }
            Ok(())
        }
        AdapterCommand::Rm(a) => {
            on.ask(SandboxRequest::AdapterRemove { id: a.id.clone() })?;
            eprintln!("Removed {}.", a.id);
            Ok(())
        }
    }
}

/// The account a verb acts on, `None` for the only one the server holds.
struct On(Option<String>);

impl On {
    /// Sends one verb. A server from before `dray sandbox` refuses the line by
    /// its version; that refusal names the app, which reads wrong for a server
    /// reached over SSH, so it is said again here.
    fn ask(&self, verb: SandboxRequest) -> Result<Value, String> {
        match send(Request::Sandbox(SandboxCall { verb, account: self.0.clone() }))? {
            Response::Sandbox { data } => Ok(data),
            Response::Error { message } if message.contains("the app speaks v") => {
                Err(format!("`dray sandbox` needs a newer Dray server than this one ({message})"))
            }
            Response::Error { message } => Err(message),
            other => Err(unexpected(other)),
        }
    }

    /// ` --account <it>` for a command this one prints, or nothing.
    fn flag(&self) -> String {
        self.0.as_deref().map(flag).unwrap_or_default()
    }

    /// The account named, by its id, for a wait that asks again and again:
    /// a name can move to another account mid-wait, when one is removed.
    fn pinned(&self) -> Result<On, String> {
        if self.0.is_none() {
            return Ok(On(None));
        }
        let status = self.ask(SandboxRequest::Status)?;
        Ok(On(text(&status["account"]).or_else(|| self.0.clone())))
    }
}

/// ` --account <id>`, quoted where a shell would split it.
fn flag(account: &str) -> String {
    if account.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        format!(" --account {account}")
    } else {
        format!(" --account '{}'", account.replace('\'', "'\\''"))
    }
}

fn base(on: &On, command: BaseCommand) -> Result<(), String> {
    match command {
        BaseCommand::Ls => {
            let status = on.ask(SandboxRequest::Status)?;
            match status["accounts"].is_array() {
                true => print_accounts(&status, on.0.is_some(), |a| base_lines(&a["bases"], &a.hint)),
                false => print_lines(base_lines(&status["bases"], &on.flag())),
            }
            Ok(())
        }
        BaseCommand::Show(r) => {
            let base = on.ask(SandboxRequest::Show { repo: r.repo })?;
            if r.json {
                return print_json(&base);
            }
            print_base(&base, &on.flag());
            Ok(())
        }
        BaseCommand::Detect(d) => {
            let found = on.ask(SandboxRequest::Detect { repo: d.repo.clone(), save: d.save })?;
            if d.json {
                return print_json(&found);
            }
            print_detected(&found);
            if d.save {
                eprintln!("Saved: what the setup left empty is filled from this.");
            }
            let missing = list(&found["envMissing"]);
            if !missing.is_empty() {
                eprintln!(
                    "The repo lists env vars the base has no value for: {}. Ask the user for them with `dray secret request`, then `dray sandbox base set {}{} --env-file <file>`.",
                    missing.join(", "),
                    d.repo,
                    on.flag()
                );
            }
            Ok(())
        }
        BaseCommand::Set(s) => {
            let repo = s.repo.clone();
            let change = setup_change(s)?;
            let base = on.ask(SandboxRequest::Set { repo, change })?;
            print_base(&base, &on.flag());
            eprintln!("Saved. `dray sandbox base build {}{}` builds it.", text(&base["repo"]).unwrap_or_default(), on.flag());
            Ok(())
        }
        BaseCommand::Build(b) => {
            on.ask(SandboxRequest::Build { repo: b.repo.clone(), fresh: b.fresh })?;
            if b.no_wait {
                eprintln!("Building. `dray sandbox base wait {}{}` follows it.", b.repo, on.flag());
                return Ok(());
            }
            follow(on, &b.repo, None)
        }
        BaseCommand::Wait(w) => follow(on, &w.repo, w.max_minutes.map(|m| Duration::from_secs(m * 60))),
        BaseCommand::Cancel(r) => {
            on.ask(SandboxRequest::Cancel { repo: r.repo.clone() })?;
            eprintln!("Called off the build of {}, its sandbox deleted.", r.repo);
            Ok(())
        }
        BaseCommand::Log(l) => {
            let found = on.ask(SandboxRequest::Log { repo: l.repo, app: l.app })?;
            if let Some(step) = text(&found["step"]) {
                eprintln!("{step}");
            }
            print!("{}", text(&found["text"]).unwrap_or_default());
            Ok(())
        }
        BaseCommand::Rm(r) => {
            on.ask(SandboxRequest::Remove { repo: r.repo.clone() })?;
            eprintln!("Deleted the base of {}.", r.repo);
            Ok(())
        }
    }
}

/// A key or code from `file`, else stdin; never from a terminal, where it
/// would be typed into a transcript.
fn read_secret(file: Option<PathBuf>, what: &str) -> Result<String, String> {
    let raw = match file {
        Some(path) => std::fs::read_to_string(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?,
        None if std::io::stdin().is_terminal() => {
            let flag = if what == "key" { "--key-file" } else { "--file" };
            return Err(format!("pass the {what} with {flag} <path> or on stdin"));
        }
        None => {
            let mut raw = String::new();
            std::io::stdin().read_to_string(&mut raw).map_err(|e| e.to_string())?;
            raw
        }
    };
    let value = raw.trim().to_string();
    if value.is_empty() {
        return Err(format!("the {what} is empty"));
    }
    Ok(value)
}

fn setup_change(s: Set) -> Result<SandboxSetupChange, String> {
    let mut change = SandboxSetupChange { branch: s.branch, runtime: s.runtime, install: s.install, ..Default::default() };
    if let Some(path) = s.app {
        change.apps.push(SandboxAppChange {
            path,
            name: s.name,
            enabled: if s.on { Some(true) } else if s.off { Some(false) } else { None },
            build: s.build,
            test: s.test,
            remove: s.rm_app,
        });
    }
    if let Some(path) = s.env_file {
        let raw = if path.as_os_str() == "-" {
            let mut raw = String::new();
            std::io::stdin().read_to_string(&mut raw).map_err(|e| e.to_string())?;
            raw
        } else {
            std::fs::read_to_string(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?
        };
        for (name, value) in dotenv(&raw) {
            change.env.push(SandboxEnvChange { name, value: Some(value), remove: false });
        }
    }
    for name in s.rm_env {
        change.env.push(SandboxEnvChange { name, value: None, remove: true });
    }
    Ok(change)
}

/// `NAME=value` lines, `export ` and quotes allowed, comments skipped.
fn dotenv(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let line = line.strip_prefix("export ").unwrap_or(line);
            if line.starts_with('#') {
                return None;
            }
            let (name, value) = line.split_once('=')?;
            let value = value.trim();
            let unquoted = ['"', '\'']
                .iter()
                .find_map(|q| value.strip_prefix(*q).and_then(|v| v.strip_suffix(*q)))
                .unwrap_or(value);
            Some((name.trim().to_string(), unquoted.to_string()))
        })
        .filter(|(name, _)| !name.is_empty())
        .collect()
}

/// Follows a sign-in until it lands, fails, or waits on a code only the user
/// has, saying what the user must do at each point.
fn sign_in(on: &On, agent: String) -> Result<(), String> {
    let on = &on.pinned()?;
    let mut now = on.ask(SandboxRequest::SignInStart { agent: agent.clone() })?;
    let mut said = String::new();
    let started = Instant::now();
    loop {
        let state = text(&now["state"]).unwrap_or_default();
        let step = text(&now["step"]).unwrap_or_default();
        if step != said && !step.is_empty() {
            eprintln!("{step}");
            said = step;
        }
        match state.as_str() {
            "done" => {
                eprintln!("Signed in {agent}. New bases carry it.");
                return Ok(());
            }
            "failed" => return Err(text(&now["error"]).unwrap_or_else(|| format!("the {agent} sign-in failed"))),
            "waiting" => {
                if let Some(url) = text(&now["url"]) {
                    let code = text(&now["code"]).map(|c| format!(" and enter the code {c}")).unwrap_or_default();
                    println!("The user must open {url}{code}.");
                }
                if now["paste"].as_bool() == Some(true) {
                    println!(
                        "The page then shows a code to bring back. Ask the user for it with `dray secret request`, then `dray sandbox signin code{} --file <file>`.",
                        on.flag()
                    );
                    return Ok(());
                }
            }
            _ => {}
        }
        if started.elapsed() > Duration::from_secs(15 * 60) {
            return Err(format!("the {agent} sign-in is still waiting; `dray sandbox signin ls{}` shows when it lands", on.flag()));
        }
        std::thread::sleep(Duration::from_secs(3));
        now = on.ask(SandboxRequest::SignInProgress)?;
        if now.is_null() {
            return Err("the sign-in was called off".into());
        }
    }
}

/// Follows `repo`'s build, a line per step as it moves, then how each app did.
fn follow(on: &On, repo: &str, cap: Option<Duration>) -> Result<(), String> {
    let on = &on.pinned()?;
    let started = Instant::now();
    let mut seen: Vec<String> = Vec::new();
    let tty = std::io::stderr().is_terminal();
    loop {
        let base = on.ask(SandboxRequest::Show { repo: repo.to_string() })?;
        for step in base["steps"].as_array().into_iter().flatten() {
            let line = format!("{:8} {}", text(&step["state"]).unwrap_or_default(), step_name(step));
            let key = line.clone();
            if !seen.contains(&key) && text(&step["state"]).is_some_and(|s| s != "waiting") {
                eprintln!("{line}");
                seen.push(key);
            }
        }
        match text(&base["status"]).as_deref() {
            Some("building") => {}
            Some("failed") => {
                print_failures(repo, &base, &on.flag());
                let at = failed_step(&base).map(|s| format!(" at {}", text(&s["name"]).unwrap_or_default())).unwrap_or_default();
                return Err(format!("the build failed{at}"));
            }
            _ => {
                print_outcome(repo, &base, &on.flag());
                return Ok(());
            }
        }
        if cap.is_some_and(|cap| started.elapsed() > cap) {
            eprintln!("Still building. `dray sandbox base wait {repo}{}` follows it again.", on.flag());
            return Ok(());
        }
        if tty {
            let _ = std::io::stderr().flush();
        }
        std::thread::sleep(Duration::from_secs(10));
    }
}

/// A step's name, an app's path beside its build. A failed step's detail is
/// its error, printed under it instead.
fn step_name(step: &Value) -> String {
    let name = text(&step["name"]).unwrap_or_default();
    match text(&step["detail"]) {
        Some(detail) if name.starts_with("Build ") && text(&step["state"]).as_deref() != Some("failed") => format!("{name} ({detail})"),
        _ => name,
    }
}

fn failed_step(base: &Value) -> Option<&Value> {
    base["steps"].as_array()?.iter().find(|s| text(&s["state"]).as_deref() == Some("failed"))
}

/// Each failed step with the lines saying why, and how to read its whole log.
fn print_failures(repo: &str, base: &Value, flag: &str) {
    let steps = base["steps"].as_array().cloned().unwrap_or_default();
    let failed: Vec<&Value> = steps.iter().filter(|s| text(&s["state"]).as_deref() == Some("failed")).collect();
    for step in &failed {
        println!("\nFAILED {}", text(&step["name"]).unwrap_or_default());
        if let Some(why) = text(&step["detail"]).or_else(|| text(&base["error"])) {
            println!("{why}");
        }
        if let Some(key) = text(&step["log"]) {
            // An app's log is asked for by its path; Install's is the build's first.
            let app = base["failedApps"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|f| text(&f["log"]).as_deref() == Some(key.as_str()))
                .and_then(|f| text(&f["path"]));
            match app {
                Some(path) => println!("Full log: dray sandbox base log {repo}{flag} --app {path}"),
                None => println!("Full log: dray sandbox base log {repo}{flag}"),
            }
        }
    }
    // A base from before steps carried their error lists its apps' alone.
    if failed.is_empty() {
        for f in base["failedApps"].as_array().into_iter().flatten() {
            println!("\nFAILED {}\n{}", text(&f["path"]).unwrap_or_default(), text(&f["error"]).unwrap_or_default());
        }
    }
}

/// How the build went: apps built and failed, and that a base build runs no
/// app's tests, which a reader of "built" would otherwise take for run.
fn print_outcome(repo: &str, base: &Value, flag: &str) {
    let steps = base["steps"].as_array().cloned().unwrap_or_default();
    let builds = || steps.iter().filter(|s| text(&s["name"]).is_some_and(|n| n.starts_with("Build ")));
    let built = builds().filter(|s| text(&s["state"]).as_deref() == Some("done")).count();
    let failed = base["failedApps"].as_array().map_or(0, Vec::len);
    let apps = |n: usize| if n == 1 { "1 app".to_string() } else { format!("{n} apps") };
    println!("Ready: {} built, {failed} failed. Tests not run: a base build only builds.", apps(built));
    print_failures(repo, base, flag);
}

/// A server from before several accounts: its one provider's line.
fn print_providers(status: &Value) {
    for p in status["providers"].as_array().into_iter().flatten() {
        let state = account_state(&p["account"])
            .unwrap_or_else(|| format!("not connected — `dray sandbox connect {}`", text(&p["id"]).unwrap_or_default()));
        println!("{}  {state}", text(&p["name"]).unwrap_or_default());
    }
}

/// "connected as …", or none where the account isn't connected.
fn account_state(account: &Value) -> Option<String> {
    if account["connected"].as_bool() != Some(true) {
        return None;
    }
    Some(match (text(&account["login"]), text(&account["error"])) {
        (_, Some(error)) => format!("connected, but: {error}"),
        (Some(login), None) => format!("connected as {login}"),
        (None, None) => "connected".into(),
    })
}

/// One account of a status, with the flag its printed commands carry.
struct Shown<'a> {
    account: &'a Value,
    hint: String,
}

impl std::ops::Index<&str> for Shown<'_> {
    type Output = Value;
    fn index(&self, key: &str) -> &Value {
        &self.account[key]
    }
}

/// The accounts a listing draws: the one named alone, else all of them.
/// `None` from a server from before several accounts, or one holding one.
fn accounts_shown(status: &Value, named: bool) -> Option<Vec<Shown<'_>>> {
    let all = status["accounts"].as_array()?;
    if !named && all.len() < 2 {
        return None;
    }
    let several = all.len() > 1;
    let chosen = text(&status["account"]);
    Some(
        all.iter()
            .filter(|a| !named || text(&a["id"]) == chosen)
            .map(|account| Shown {
                account,
                hint: if several { flag(&text(&account["id"]).unwrap_or_default()) } else { String::new() },
            })
            .collect(),
    )
}

/// A server holding no account at all, rather than one from before accounts.
fn none_held(status: &Value) -> bool {
    status["accounts"].as_array().is_some_and(Vec::is_empty)
}

/// The providers the server holds no account on, as (id, name): what the
/// app's Add sandbox menu offers beside the accounts.
fn unconnected(status: &Value) -> Vec<(String, String)> {
    let held: Vec<String> = status["accounts"].as_array().into_iter().flatten().filter_map(|a| text(&a["provider"])).collect();
    status["providers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((text(&p["id"])?, text(&p["name"])?)))
        .filter(|(id, _)| !held.contains(id))
        .collect()
}

/// A line per provider where none is connected, as the app draws a row
/// each; else one line after the accounts naming the rest.
fn print_unconnected(status: &Value) {
    let rest = unconnected(status);
    if rest.is_empty() {
        return;
    }
    if none_held(status) {
        rest.iter().for_each(|(id, name)| println!("{name}  not connected — `dray sandbox connect {id}`"));
        return;
    }
    let names: Vec<&str> = rest.iter().map(|(_, name)| name.as_str()).collect();
    println!("\nNot connected: {}. `dray sandbox connect <provider>` connects one.", names.join(", "));
}

/// Each account under its label, as the app names it, with `each`'s lines
/// for it, indented under it where there are several.
fn print_accounts(status: &Value, named: bool, each: impl Fn(&Shown) -> Vec<String>) {
    let all = status["accounts"].as_array().cloned().unwrap_or_default();
    if all.is_empty() {
        print_unconnected(status);
        return;
    }
    let shown = match accounts_shown(status, named) {
        Some(shown) => shown,
        None => all.iter().map(|account| Shown { account, hint: String::new() }).collect(),
    };
    for (i, a) in shown.iter().enumerate() {
        if i > 0 {
            println!();
        }
        let label = text(&a["label"]).unwrap_or_default();
        let id = text(&a["id"]).unwrap_or_default();
        // The id where the label alone can't be passed back unambiguously.
        let head = if shown.len() > 1 || label != text(&a["providerName"]).unwrap_or_default() { format!("{label} ({id})") } else { label };
        let state = account_state(&a["account"]).unwrap_or_else(|| "not connected".into());
        println!("{head}  {state}");
        let indent = if shown.len() > 1 { "  " } else { "" };
        each(a).iter().for_each(|line| println!("{indent}{line}"));
    }
}

fn print_lines(lines: Vec<String>) {
    lines.iter().for_each(|line| println!("{line}"));
}

fn sign_in_lines(sign_ins: &Value, hint: &str) -> Vec<String> {
    let Some(map) = sign_ins.as_object() else { return Vec::new() };
    let mut lines = Vec::new();
    for (agent, label) in [("claude", "Claude"), ("codex", "Codex"), ("github", "GitHub"), ("grok", "Grok"), ("fx", "fx"), ("pi", "pi"), ("opencode", "OpenCode"), ("antigravity", "Antigravity")] {
        match map.get(agent) {
            Some(Value::Object(s)) => {
                let who = s.get("who").and_then(Value::as_str).map(|w| format!(" as {w}")).unwrap_or_default();
                lines.push(format!("  {label}: signed in{who}"));
            }
            _ if matches!(agent, "claude" | "codex" | "github") => {
                let id = if agent == "github" { "gh" } else { agent };
                lines.push(format!("  {label}: not signed in — `dray sandbox signin add {id}{hint}`"));
            }
            _ => {}
        }
    }
    lines.insert(0, "Sign-ins (a base needs GitHub and one agent)".into());
    lines
}

fn base_lines(bases: &Value, hint: &str) -> Vec<String> {
    let bases = bases.as_array().cloned().unwrap_or_default();
    if bases.is_empty() {
        return vec![format!("No bases. `dray sandbox base detect <owner/name> --save{hint}` starts one.")];
    }
    let mut lines = vec!["Bases".to_string()];
    for b in &bases {
        let mut line = format!("  {}  {}", text(&b["repo"]).unwrap_or_default(), text(&b["status"]).unwrap_or_default());
        if let Some(at) = text(&b["builtAt"]) {
            line.push_str(&format!(" · built {at}"));
        }
        match b["failedApps"].as_u64() {
            Some(n) if n > 0 => line.push_str(&format!(" · {n} app(s) failed")),
            _ => {}
        }
        if let Some(at) = text(&b["cancelledAt"]) {
            line.push_str(&format!(" · last build cancelled {at}"));
        }
        if b["setUp"].as_bool() == Some(false) {
            line.push_str(" · no setup");
        }
        lines.push(line);
    }
    lines
}

fn print_setup(setup: &Value) {
    let or = |v: &Value, none: &str| text(v).filter(|s| !s.is_empty()).unwrap_or_else(|| none.to_string());
    println!("Branch   {}", or(&setup["branch"], "(the repo's default)"));
    println!("Runtime  {}", or(&setup["runtime"], "(none)"));
    println!("Install  {}", or(&setup["install"], "(none)"));
    let env = list(&setup["env"]);
    println!("Env      {}", if env.is_empty() { "(none)".into() } else { env.join(", ") });
    println!("Apps");
    for app in setup["apps"].as_array().into_iter().flatten() {
        let on = if app["enabled"].as_bool() == Some(true) { "on " } else { "off" };
        println!("  {on}  {}  {}", text(&app["name"]).unwrap_or_default(), text(&app["path"]).unwrap_or_default());
        for (label, key) in [("build", "build"), ("test", "test")] {
            if let Some(cmd) = text(&app[key]).filter(|c| !c.is_empty()) {
                println!("         {label}: {cmd}");
            }
        }
    }
}

fn print_base(base: &Value, flag: &str) {
    let mut head = format!("{} · {}", text(&base["repo"]).unwrap_or_default(), text(&base["status"]).unwrap_or_default());
    if let Some(at) = text(&base["builtAt"]) {
        head.push_str(&format!(" · built {at}"));
    }
    if let Some(at) = text(&base["cancelledAt"]) {
        head.push_str(&format!(" · last build cancelled {at}"));
    }
    println!("{head}");
    if base["setup"].is_null() {
        println!("No setup saved. `dray sandbox base detect {} --save{flag}` saves one.", text(&base["repo"]).unwrap_or_default());
    } else {
        print_setup(&base["setup"]);
    }
    let steps: Vec<String> = base["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| format!("  {:8} {}", text(&s["state"]).unwrap_or_default(), step_name(s)))
        .collect();
    if !steps.is_empty() {
        println!("Last build");
        steps.iter().for_each(|s| println!("{s}"));
    }
    let repo = text(&base["repo"]).unwrap_or_default();
    // A build that died before its steps were written has its error alone.
    if failed_step(base).is_none() {
        if let Some(error) = text(&base["error"]) {
            println!("Build error: {error}");
        }
    }
    print_failures(&repo, base, flag);
}

fn print_detected(found: &Value) {
    println!("Read from {}", text(&found["from"]).unwrap_or_default());
    let d = &found["detected"];
    let apps: Vec<Value> = d["apps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            serde_json::json!({
                "name": a["name"], "path": a["path"], "build": a["build"], "test": a["test"],
                "enabled": !a["build"].is_null() || !a["test"].is_null(),
            })
        })
        .collect();
    print_setup(&serde_json::json!({ "runtime": d["runtime"], "install": d["install"], "env": d["env"], "apps": apps }));
}

fn print_json(value: &Value) -> Result<(), String> {
    println!("{}", serde_json::to_string_pretty(value).map_err(|e| e.to_string())?);
    Ok(())
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn list(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_dotenv_file() {
        let vars = dotenv("# db\nexport DATABASE_URL=\"postgres://x\"\nTOKEN='a b'\nPLAIN=v=1\n\nnot a line\n");
        let want = [("DATABASE_URL", "postgres://x"), ("TOKEN", "a b"), ("PLAIN", "v=1")];
        assert_eq!(vars.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect::<Vec<_>>(), want);
    }
}
