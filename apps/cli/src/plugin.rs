//! `dray plugin`: installs, lists and removes plugins on the server (#2256).
//! A plugin is a folder holding `plugin.json` and the program answering it;
//! every plugin is a sandbox provider today.

use clap::{Args, Subcommand};
use dray_proto::{PluginRequest, Request, Response};
use serde_json::Value;

use crate::{send, unexpected};

#[derive(Subcommand)]
pub enum PluginCommand {
    /// Install a plugin on the server, replacing one with the same id. A
    /// sandbox plugin then connects with `dray sandbox connect <id>`. The
    /// source is a folder or a git URL; a bare name is kept for the plugin
    /// marketplace, which isn't here yet.
    #[command(after_help = "dray plugin add ./cubicle\n\
                            dray plugin add https://github.com/acme/dray-cubicle.git")]
    Add(PluginSource),
    /// The plugins installed on the server.
    Ls,
    /// Take a plugin out. Disconnect its account first.
    Rm(PluginId),
}

#[derive(Args)]
pub struct PluginSource {
    /// A folder holding plugin.json, or a git URL of one.
    source: String,
}

#[derive(Args)]
pub struct PluginId {
    /// The plugin's id, as `ls` prints it.
    id: String,
}

pub fn run(command: PluginCommand) -> Result<(), String> {
    match command {
        PluginCommand::Add(a) => {
            let added = ask(PluginRequest::Add { source: resolve(&a.source)? })?;
            let id = text(&added["id"]).unwrap_or_default();
            let name = text(&added["name"]).unwrap_or_else(|| id.clone());
            eprintln!("Added {name}. `dray sandbox connect {id} --key-file <path>` connects it with its key.");
            Ok(())
        }
        PluginCommand::Ls => {
            let all = ask(PluginRequest::List)?;
            let all = all.as_array().cloned().unwrap_or_default();
            if all.is_empty() {
                eprintln!("No plugins installed. `dray plugin add <folder or git url>` installs one.");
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
        PluginCommand::Rm(p) => {
            ask(PluginRequest::Remove { id: p.id.clone() })?;
            eprintln!("Removed {}.", p.id);
            Ok(())
        }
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

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}
