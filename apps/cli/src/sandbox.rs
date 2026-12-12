//! `dray sandbox`: what Settings › Sandboxes does, for an agent (#2015) —
//! the provider's key, the sign-ins a base carries, and each project's base:
//! its setup, detecting it again, building it and reading how each app did.
//! The server answers with the page's own JSON; this file only prints it.

use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use clap::{Args, Subcommand};
use dray_proto::{Request, Response, SandboxAppChange, SandboxEnvChange, SandboxRequest, SandboxSetupChange};
use serde_json::Value;

use crate::{send, unexpected};

#[derive(Subcommand)]
pub enum SandboxCommand {
    /// Each provider and whether it is connected, the sign-ins bases carry,
    /// and every project's base.
    Ls,
    /// Connect a provider with its API key. The key is read from --key-file or
    /// stdin, never an argument: ask the user for it with `dray secret request`.
    #[command(after_help = "dray sandbox connect boat --key-file \"$path\"")]
    Connect(Connect),
    /// Forget a provider's key. Its sandboxes and bases stay in the account.
    Disconnect(Provider),
    /// The logins every base carries, signed in once on the sign-ins sandbox.
    #[command(subcommand, arg_required_else_help = true)]
    Signin(SigninCommand),
    /// A project's base: the sandbox tasks start from, with the project
    /// installed and built.
    #[command(subcommand, arg_required_else_help = true)]
    Base(BaseCommand),
}

#[derive(Args)]
pub struct Provider {
    /// The provider: boat.
    provider: String,
}

#[derive(Args)]
pub struct Connect {
    /// The provider: boat.
    provider: String,
    /// A file holding the key, such as the one `dray secret request` saves.
    /// Without it the key is read from stdin.
    #[arg(long, value_name = "PATH")]
    key_file: Option<PathBuf>,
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

/// `dray sandbox …`.
pub fn run(command: SandboxCommand) -> Result<(), String> {
    match command {
        SandboxCommand::Ls => {
            let status = ask(SandboxRequest::Status)?;
            print_providers(&status);
            print_sign_ins(&status["signIns"]);
            print_bases(&status["bases"]);
            Ok(())
        }
        SandboxCommand::Connect(c) => {
            let key = read_secret(c.key_file, "key")?;
            let account = ask(SandboxRequest::Connect { provider: c.provider.clone(), key })?;
            match text(&account["login"]) {
                Some(login) => eprintln!("Connected {} as {login}.", c.provider),
                None => eprintln!("Connected {}.", c.provider),
            }
            Ok(())
        }
        SandboxCommand::Disconnect(p) => {
            ask(SandboxRequest::Disconnect { provider: p.provider.clone() })?;
            eprintln!("Disconnected {}. Its sandboxes and bases stay in the account.", p.provider);
            Ok(())
        }
        SandboxCommand::Signin(SigninCommand::Ls) => {
            print_sign_ins(&ask(SandboxRequest::Status)?["signIns"]);
            Ok(())
        }
        SandboxCommand::Signin(SigninCommand::Add(a)) => sign_in(a.agent),
        SandboxCommand::Signin(SigninCommand::Code(c)) => {
            let code = read_secret(c.file, "code")?;
            ask(SandboxRequest::SignInCode { code })?;
            eprintln!("Code sent. `dray sandbox signin ls` shows when the sign-in lands.");
            Ok(())
        }
        SandboxCommand::Signin(SigninCommand::Cancel) => {
            ask(SandboxRequest::SignInCancel)?;
            eprintln!("Called off.");
            Ok(())
        }
        SandboxCommand::Base(command) => base(command),
    }
}

fn base(command: BaseCommand) -> Result<(), String> {
    match command {
        BaseCommand::Ls => {
            print_bases(&ask(SandboxRequest::Status)?["bases"]);
            Ok(())
        }
        BaseCommand::Show(r) => {
            let base = ask(SandboxRequest::Show { repo: r.repo })?;
            if r.json {
                return print_json(&base);
            }
            print_base(&base);
            Ok(())
        }
        BaseCommand::Detect(d) => {
            let found = ask(SandboxRequest::Detect { repo: d.repo.clone(), save: d.save })?;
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
                    "The repo lists env vars the base has no value for: {}. Ask the user for them with `dray secret request`, then `dray sandbox base set {} --env-file <file>`.",
                    missing.join(", "),
                    d.repo
                );
            }
            Ok(())
        }
        BaseCommand::Set(s) => {
            let repo = s.repo.clone();
            let change = setup_change(s)?;
            let base = ask(SandboxRequest::Set { repo, change })?;
            print_base(&base);
            eprintln!("Saved. `dray sandbox base build {}` builds it.", text(&base["repo"]).unwrap_or_default());
            Ok(())
        }
        BaseCommand::Build(b) => {
            ask(SandboxRequest::Build { repo: b.repo.clone(), fresh: b.fresh })?;
            if b.no_wait {
                eprintln!("Building. `dray sandbox base wait {}` follows it.", b.repo);
                return Ok(());
            }
            follow(&b.repo, None)
        }
        BaseCommand::Wait(w) => follow(&w.repo, w.max_minutes.map(|m| Duration::from_secs(m * 60))),
        BaseCommand::Cancel(r) => {
            ask(SandboxRequest::Cancel { repo: r.repo.clone() })?;
            eprintln!("Called off the build of {}, its sandbox deleted.", r.repo);
            Ok(())
        }
        BaseCommand::Log(l) => {
            let found = ask(SandboxRequest::Log { repo: l.repo, app: l.app })?;
            if let Some(step) = text(&found["step"]) {
                eprintln!("{step}");
            }
            print!("{}", text(&found["text"]).unwrap_or_default());
            Ok(())
        }
        BaseCommand::Rm(r) => {
            ask(SandboxRequest::Remove { repo: r.repo.clone() })?;
            eprintln!("Deleted the base of {}.", r.repo);
            Ok(())
        }
    }
}

/// Sends one verb. A server from before `dray sandbox` refuses the line by
/// its version; that refusal names the app, which reads wrong for a server
/// reached over SSH, so it is said again here.
fn ask(request: SandboxRequest) -> Result<Value, String> {
    match send(Request::Sandbox(request))? {
        Response::Sandbox { data } => Ok(data),
        Response::Error { message } if message.contains("the app speaks v") => {
            Err(format!("`dray sandbox` needs a newer Dray server than this one ({message})"))
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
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
fn sign_in(agent: String) -> Result<(), String> {
    let mut now = ask(SandboxRequest::SignInStart { agent: agent.clone() })?;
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
                        "The page then shows a code to bring back. Ask the user for it with `dray secret request`, then `dray sandbox signin code --file <file>`."
                    );
                    return Ok(());
                }
            }
            _ => {}
        }
        if started.elapsed() > Duration::from_secs(15 * 60) {
            return Err(format!("the {agent} sign-in is still waiting; `dray sandbox signin ls` shows when it lands"));
        }
        std::thread::sleep(Duration::from_secs(3));
        now = ask(SandboxRequest::SignInProgress)?;
        if now.is_null() {
            return Err("the sign-in was called off".into());
        }
    }
}

/// Follows `repo`'s build, a line per step as it moves, then how each app did.
fn follow(repo: &str, cap: Option<Duration>) -> Result<(), String> {
    let started = Instant::now();
    let mut seen: Vec<String> = Vec::new();
    let tty = std::io::stderr().is_terminal();
    loop {
        let base = ask(SandboxRequest::Show { repo: repo.to_string() })?;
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
                print_failures(repo, &base);
                let at = failed_step(&base).map(|s| format!(" at {}", text(&s["name"]).unwrap_or_default())).unwrap_or_default();
                return Err(format!("the build failed{at}"));
            }
            _ => {
                print_outcome(repo, &base);
                return Ok(());
            }
        }
        if cap.is_some_and(|cap| started.elapsed() > cap) {
            eprintln!("Still building. `dray sandbox base wait {repo}` follows it again.");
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
fn print_failures(repo: &str, base: &Value) {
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
                Some(path) => println!("Full log: dray sandbox base log {repo} --app {path}"),
                None => println!("Full log: dray sandbox base log {repo}"),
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
fn print_outcome(repo: &str, base: &Value) {
    let steps = base["steps"].as_array().cloned().unwrap_or_default();
    let builds = || steps.iter().filter(|s| text(&s["name"]).is_some_and(|n| n.starts_with("Build ")));
    let built = builds().filter(|s| text(&s["state"]).as_deref() == Some("done")).count();
    let failed = base["failedApps"].as_array().map_or(0, Vec::len);
    let apps = |n: usize| if n == 1 { "1 app".to_string() } else { format!("{n} apps") };
    println!("Ready: {} built, {failed} failed. Tests not run: a base build only builds.", apps(built));
    print_failures(repo, base);
}

fn print_providers(status: &Value) {
    for p in status["providers"].as_array().into_iter().flatten() {
        let account = &p["account"];
        let state = if account["connected"].as_bool() == Some(true) {
            match (text(&account["login"]), text(&account["error"])) {
                (_, Some(error)) => format!("connected, but: {error}"),
                (Some(login), None) => format!("connected as {login}"),
                (None, None) => "connected".into(),
            }
        } else {
            format!("not connected — `dray sandbox connect {}`", text(&p["id"]).unwrap_or_default())
        };
        println!("{}  {state}", text(&p["name"]).unwrap_or_default());
    }
}

fn print_sign_ins(sign_ins: &Value) {
    let Some(map) = sign_ins.as_object() else { return };
    let mut lines = Vec::new();
    for (agent, label) in [("claude", "Claude"), ("codex", "Codex"), ("github", "GitHub"), ("grok", "Grok"), ("fx", "fx"), ("pi", "pi"), ("opencode", "OpenCode"), ("antigravity", "Antigravity")] {
        match map.get(agent) {
            Some(Value::Object(s)) => {
                let who = s.get("who").and_then(Value::as_str).map(|w| format!(" as {w}")).unwrap_or_default();
                lines.push(format!("  {label}: signed in{who}"));
            }
            _ if matches!(agent, "claude" | "codex" | "github") => {
                let id = if agent == "github" { "gh" } else { agent };
                lines.push(format!("  {label}: not signed in — `dray sandbox signin add {id}`"));
            }
            _ => {}
        }
    }
    println!("Sign-ins (a base needs GitHub and one agent)");
    for line in lines {
        println!("{line}");
    }
}

fn print_bases(bases: &Value) {
    let bases = bases.as_array().cloned().unwrap_or_default();
    if bases.is_empty() {
        println!("No bases. `dray sandbox base detect <owner/name> --save` starts one.");
        return;
    }
    println!("Bases");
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
        println!("{line}");
    }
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

fn print_base(base: &Value) {
    let mut head = format!("{} · {}", text(&base["repo"]).unwrap_or_default(), text(&base["status"]).unwrap_or_default());
    if let Some(at) = text(&base["builtAt"]) {
        head.push_str(&format!(" · built {at}"));
    }
    if let Some(at) = text(&base["cancelledAt"]) {
        head.push_str(&format!(" · last build cancelled {at}"));
    }
    println!("{head}");
    if base["setup"].is_null() {
        println!("No setup saved. `dray sandbox base detect {} --save` saves one.", text(&base["repo"]).unwrap_or_default());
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
    print_failures(&repo, base);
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
