//! `dray plugin`: installs, lists and removes plugins on the server (#2256).
//! A plugin is a folder holding `plugin.json` and the program answering it;
//! it is a sandbox provider or an issue tracker.

use clap::{Args, Subcommand};
use dray_proto::{PluginRequest, Request, Response};
use serde_json::Value;

use crate::{send, unexpected};

#[derive(Subcommand)]
pub enum PluginCommand {
    /// Install a plugin on the server, replacing one with the same id. A
    /// sandbox plugin then connects with `dray sandbox connect <id>`, an issue
    /// tracker with `dray issue connect <id>`. The source is a marketplace name, a folder or a git URL. A marketplace
    /// plugin installs the commit its listing pins, after you confirm.
    #[command(after_help = "dray plugin add cubicle\n\
                            dray plugin add ./cubicle\n\
                            dray plugin add https://github.com/acme/dray-cubicle.git")]
    Add(PluginSource),
    /// The plugins installed on the server.
    Ls,
    /// Take a plugin out. Disconnect its account first.
    Rm(PluginId),
    /// Run an issue tracker plugin against the rules and say what breaks one.
    /// The folder alone checks its manifest; with its fields, or the sign-in
    /// of one already connected, it asks the tracker too. Exits 1 where a rule
    /// is broken.
    #[command(after_help = "dray plugin check ./jira\n\
                            dray plugin check ./jira --set site=https://… --set email=… --file token=/path/to/token\n\
                            dray plugin check jira --write-to \"Test project\"")]
    Check(Check),
}

#[derive(Args)]
pub struct PluginSource {
    /// A marketplace name, a folder holding plugin.json, or a git URL of one.
    source: String,
    /// Install a marketplace plugin without asking first.
    #[arg(long, short)]
    yes: bool,
}

#[derive(Args)]
pub struct Check {
    /// The plugin's folder, or an installed tracker's id.
    source: String,
    #[command(flatten)]
    fields: crate::issue::Fields,
    /// Also make one test issue in this project, comment on it and close it.
    /// Name a project made for testing: the issue stays there, closed.
    #[arg(long, value_name = "PROJECT")]
    write_to: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct PluginId {
    /// The plugin's id, as `ls` prints it.
    id: String,
}

pub fn run(command: PluginCommand) -> Result<(), String> {
    match command {
        PluginCommand::Add(a) => {
            let mut source = resolve(&a.source)?;
            if is_name(&source) {
                source = confirm(&source, a.yes)?;
            }
            let added = ask(PluginRequest::Add { source })?;
            let id = text(&added["id"]).unwrap_or_default();
            let name = text(&added["name"]).unwrap_or_else(|| id.clone());
            eprintln!("Added {name}. {}", match added["kind"].as_str() {
                Some("issues") => format!("`dray issue connect {id}` says what it needs and connects it."),
                _ => format!("`dray sandbox connect {id} --key-file <path>` connects it with its key."),
            });
            Ok(())
        }
        PluginCommand::Ls => {
            let all = ask(PluginRequest::List)?;
            let all = all.as_array().cloned().unwrap_or_default();
            if all.is_empty() {
                eprintln!("No plugins installed. `dray plugin add <name>` installs one from the marketplace: https://drayhq.com/plugins");
            }
            for p in all {
                let id = text(&p["id"]).unwrap_or_default();
                let name = text(&p["name"]).unwrap_or_default();
                let version = text(&p["version"]).map(|v| format!(" {v}")).unwrap_or_default();
                let commands: Vec<String> =
                    p["commands"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                let extra = if commands.is_empty() { String::new() } else { format!("  ({})", commands.join(", ")) };
                println!("{id}  {name}{version}{extra}");
            }
            Ok(())
        }
        PluginCommand::Check(c) => check(c),
        PluginCommand::Rm(p) => {
            ask(PluginRequest::Remove { id: p.id.clone() })?;
            eprintln!("Removed {}.", p.id);
            Ok(())
        }
    }
}

fn check(c: Check) -> Result<(), String> {
    let source = resolve(&c.source)?;
    // The folder's own manifest says which fields are secret.
    let manifest: Value = std::fs::read_to_string(std::path::Path::new(&source).join("plugin.json"))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let known = manifest["fields"].as_array().cloned().unwrap_or_default();
    let fields = crate::issue::read_fields(c.fields, &known)?;
    let report = ask(PluginRequest::Check { source, fields, write_to: c.write_to })?;
    if c.json {
        println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    }
    let lines = report["lines"].as_array().cloned().unwrap_or_default();
    let failed = lines.iter().filter(|l| l["verdict"] == "fail").count();
    if !c.json {
        for l in &lines {
            let mark = match l["verdict"].as_str() {
                Some("pass") => "ok  ",
                Some("warn") => "note",
                _ => "FAIL",
            };
            println!("{mark}  {}: {}", text(&l["step"]).unwrap_or_default(), text(&l["said"]).unwrap_or_default());
        }
        if report["asked"] != true && failed == 0 {
            eprintln!("The folder reads. Give its fields with --set and --file to check it against the tracker.");
        }
    }
    match failed {
        0 => Ok(()),
        1 => Err("1 rule is broken.".into()),
        n => Err(format!("{n} rules are broken.")),
    }
}

/// Sends one verb. A server from before plugins refuses the line by its
/// version, naming the app, which reads wrong for a server reached over SSH.
fn ask(verb: PluginRequest) -> Result<Value, String> {
    match send(Request::Plugin(verb))? {
        Response::Plugin { data } => Ok(data),
        Response::Error { message } if message.contains("the app speaks v") => {
            Err(format!("`dray plugin` needs a newer Dray server than this one ({message})"))
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// `add`'s one argument as the server reads it. A folder goes absolute, since
/// the server copies it off this machine's disk (the socket is local); a git
/// URL and a bare name, a marketplace listing's, go as they are, so the
/// marketplace needs no change here.
fn resolve(source: &str) -> Result<String, String> {
    let path = std::path::Path::new(source);
    let looks_like_path = source.starts_with(['.', '/', '~']) || source.contains(std::path::MAIN_SEPARATOR);
    if dray_proto::plugin_source_is_git(source) || (!looks_like_path && !path.exists()) {
        return Ok(source.to_string());
    }
    let canonical = std::fs::canonicalize(path).map_err(|e| format!("could not read {source}: {e}"))?;
    Ok(canonical.display().to_string())
}

/// A marketplace name: what `resolve` leaves that is neither a path nor a
/// git URL, and the server reads the same way.
fn is_name(source: &str) -> bool {
    !source.is_empty() && source.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Shows who made a marketplace plugin and where it comes from, and asks.
/// Answers the source pinned to the commit shown, so the server installs
/// that one or refuses.
fn confirm(name: &str, yes: bool) -> Result<String, String> {
    let l = ask(PluginRequest::Listing { name: name.to_ascii_lowercase() })?;
    let field = |k: &str| text(&l[k]).unwrap_or_default();
    let commit = field("commit");
    let version = text(&l["version"]).map(|v| format!(" {v}")).unwrap_or_default();
    eprintln!("{}{version}: {}", field("title"), field("description"));
    eprintln!("By {}, from https://github.com/{} at {}", field("author"), field("repo"), &commit[..commit.len().min(7)]);
    eprintln!("A plugin runs code on this machine.");
    if !yes {
        use std::io::{BufRead, IsTerminal, Write};
        if !std::io::stdin().is_terminal() {
            return Err("Pass --yes to install it without a prompt.".into());
        }
        eprint!("Install it? [y/N] ");
        let _ = std::io::stderr().flush();
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer).map_err(|e| e.to_string())?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            return Err("Not installed.".into());
        }
    }
    Ok(format!("{}@{commit}", field("name")))
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}
