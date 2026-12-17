use std::io::{BufRead, IsTerminal};
use std::path::PathBuf;

use clap::{Args, Subcommand};
use dray_proto::{AddServer, RenameServer, Request, Response, ServerRef, ServerSummary, SetServerOn, ShareMachines};

use super::{send, setup::OnOff, unexpected};

#[derive(Subcommand)]
pub enum MachineCommand {
    /// Add a machine this one can reach. It connects before it is saved, and
    /// its name must be one no other machine has.
    #[command(after_help = "dray machine add vps root@203.0.113.7
dray machine add vps ssh -p 2222 root@203.0.113.7
dray machine add vps my-ssh-alias
cat serve-token | dray machine add vps ws://127.0.0.1:7317
dray machine add --token-file token mac wss://….relay.drayhq.com")]
    Add(Add),
    /// List the machines this one reaches and whether each answers.
    Ls(ServerLs),
    /// Take a machine off the list, and its token with it. Its agents keep
    /// running there.
    Rm(Named),
    /// Rename a machine. An empty name puts back its host.
    Rename(Rename),
    /// Connect to a machine, or try again now on one that failed. Waits for
    /// the attempt and says how it went.
    Connect(Named),
    /// Stop connecting to a machine. It stays on the list with its token, and
    /// its agents keep running there.
    Disconnect(Named),
    /// Let whoever holds this machine's token — your phone, another Mac —
    /// reach every machine on its list through it, with no pairing of their
    /// own. Off until turned on.
    Share {
        #[arg(value_enum)]
        state: OnOff,
    },
}

#[derive(Args)]
pub struct Rename {
    /// The machine's name.
    name: String,
    new_name: String,
}

#[derive(Args)]
pub struct Add {
    /// For a ws:// address, a file holding the machine's token. Without it the
    /// token is read from stdin. There is no flag taking the token itself:
    /// one typed there lands in shell history and in `ps`.
    #[arg(long)]
    token_file: Option<PathBuf>,
    /// What to call it, as `--machine` names it.
    name: String,
    /// The line you log in with (`user@host`, `ssh -p 2222 user@host`, an
    /// alias from ~/.ssh/config), or a ws:// or wss:// address — a Mac's is
    /// its Remote access address.
    #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
    address: Vec<String>,
}

#[derive(Args)]
pub struct ServerLs {
    /// One JSON array, for reading with a program.
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct Named {
    /// The machine's name.
    name: String,
}

pub fn run(command: MachineCommand) -> Result<(), String> {
    match command {
        MachineCommand::Add(args) => {
            let address = args.address.join(" ");
            // Only a URL takes a token; an SSH machine's is read over the login.
            let is_url = ["ws://", "wss://", "http://", "https://"].iter().any(|s| address.starts_with(s));
            let token = match (is_url, args.token_file) {
                (false, Some(_)) => return Err("--token-file is for a ws:// address; an SSH machine's token is read over the login".into()),
                (false, None) => None,
                (true, Some(path)) => {
                    Some(std::fs::read_to_string(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?)
                }
                (true, None) => Some(read_token()?),
            };
            // A login can take most of a minute; say why nothing is happening.
            eprintln!("Connecting to {address}…");
            let request = Request::AddServer(AddServer { name: args.name, address, token });
            match send(request)? {
                Response::Server { server } => {
                    eprintln!("Added {} ({}).", server.name, server.address);
                    Ok(())
                }
                Response::Error { message } => Err(message),
                other => Err(unexpected(other)),
            }
        }
        MachineCommand::Ls(args) => match send(Request::ListServers)? {
            Response::Servers { servers } => {
                if args.json {
                    println!("{}", serde_json::to_string_pretty(&servers).unwrap_or_default());
                } else if servers.is_empty() {
                    eprintln!("No machines.");
                } else {
                    for server in &servers {
                        println!("{}", line(server));
                    }
                }
                Ok(())
            }
            Response::Error { message } => Err(message),
            other => Err(unexpected(other)),
        },
        MachineCommand::Rm(args) => {
            let server = acted_on(Request::RemoveServer(ServerRef { name: args.name }))?;
            if let Some(warning) = unfinished_warning(&server) {
                eprintln!("{warning}");
            }
            eprintln!("Removed {}. Its tasks are cleared from this machine.", server.name);
            Ok(())
        }
        MachineCommand::Rename(args) => {
            let request = Request::RenameServer(RenameServer { name: args.name, new_name: args.new_name });
            eprintln!("Renamed it {}.", acted_on(request)?.name);
            Ok(())
        }
        MachineCommand::Connect(args) => {
            let server = acted_on(Request::SetServerOn(SetServerOn { name: args.name, on: true }))?;
            match server.status.as_str() {
                "connected" => Ok(eprintln!("{} is connected.", server.name)),
                _ => Err(format!("{} did not connect: {}", server.name, server.error.as_deref().unwrap_or(&server.status))),
            }
        }
        MachineCommand::Disconnect(args) => {
            let server = acted_on(Request::SetServerOn(SetServerOn { name: args.name, on: false }))?;
            eprintln!("{} is disconnected. `dray machine connect {}` connects it again.", server.name, server.name);
            Ok(())
        }
        MachineCommand::Share { state } => {
            let on = matches!(state, OnOff::On);
            match send(Request::ShareMachines(ShareMachines { on }))? {
                Response::MachinesShared { on: false, .. } => Ok(eprintln!("Machines are not shared.")),
                Response::MachinesShared { machines, .. } if machines.is_empty() => {
                    Ok(eprintln!("Sharing is on. There are no machines to share yet."))
                }
                Response::MachinesShared { machines, .. } => {
                    Ok(eprintln!("Sharing {} with whoever holds this machine's token.", machines.join(", ")))
                }
                Response::Error { message } => Err(message),
                other => Err(unexpected(other)),
            }
        }
    }
}

fn acted_on(request: Request) -> Result<ServerSummary, String> {
    match send(request)? {
        Response::Server { server } => Ok(server),
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// One line of stdin. A terminal is asked, so the wait doesn't read as a hang.
fn read_token() -> Result<String, String> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        eprint!("Paste the server's token (from ~/.dray/serve-token on it), then press Enter: ");
    }
    let mut token = String::new();
    stdin.lock().read_line(&mut token).map_err(|e| format!("could not read the token: {e}"))?;
    Ok(token)
}

/// What a removal says about tasks last seen running, waiting or holding an
/// unmerged PR. The server read it off what this machine kept, so a machine
/// with no app beside it says nothing.
fn unfinished_warning(server: &ServerSummary) -> Option<String> {
    let titles = &server.unfinished;
    let (one, rest) = titles.split_first()?;
    let names = rest.iter().fold(format!("\"{one}\""), |all, t| format!("{all}, \"{t}\""));
    let count = match titles.len() {
        1 => "1 task".to_string(),
        n => format!("{n} tasks"),
    };
    Some(format!(
        "Warning: {count} on {} still looked unfinished (running, waiting on you, or an unmerged PR): {names}. \
         Anything still running keeps running there.",
        server.name
    ))
}

fn line(server: &ServerSummary) -> String {
    let mut line = format!("{}  {}  {}", server.name, server.address, server.status);
    // What a bot weighs when work can only run on some machines.
    match (server.os.as_deref(), server.sandbox.as_deref()) {
        (Some(os), Some(sandbox)) => line.push_str(&format!("  {os}, {sandbox} sandbox")),
        (Some(os), None) => line.push_str(&format!("  {os}")),
        (None, Some(sandbox)) => line.push_str(&format!("  {sandbox} sandbox")),
        (None, None) => {}
    }
    if let Some(error) = server.error.as_deref().filter(|_| server.status != "connected") {
        line.push_str(&format!("  — {error}"));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    fn machine(args: &[&str]) -> MachineCommand {
        let argv = ["dray", "machine"].iter().chain(args);
        match Cli::try_parse_from(argv).map(|cli| cli.command) {
            Ok(Command::Machine(command)) => command,
            Ok(_) => panic!("not a machine command"),
            Err(e) => panic!("{e}"),
        }
    }

    /// The SSH line takes every word after the name, `-p` included, so a
    /// pasted login parses unquoted; `--token-file` has to come first.
    #[test]
    fn add_takes_the_line_whole() {
        let MachineCommand::Add(add) = machine(&["add", "vps", "ssh", "-p", "2222", "root@box"]) else { panic!() };
        assert_eq!((add.name.as_str(), add.address.join(" ")), ("vps", "ssh -p 2222 root@box".into()));
        assert!(add.token_file.is_none());

        let MachineCommand::Add(add) = machine(&["add", "--token-file", "t", "vps", "ws://box:7317"]) else { panic!() };
        assert_eq!(add.token_file, Some(PathBuf::from("t")));
        assert_eq!(add.address, ["ws://box:7317"]);

        assert!(Cli::try_parse_from(["dray", "machine", "add", "vps"]).is_err(), "no address");
    }

    #[test]
    fn a_line_names_the_os_and_a_sandbox() {
        let mut server = ServerSummary {
            id: "a1".into(),
            name: "boat-bx_x".into(),
            address: "wss://box".into(),
            status: "connected".into(),
            error: None,
            unfinished: Vec::new(),
            os: Some("linux".into()),
            sandbox: Some("boat".into()),
        };
        assert_eq!(line(&server), "boat-bx_x  wss://box  connected  linux, boat sandbox");
        server.sandbox = None;
        server.os = Some("macos".into());
        assert_eq!(line(&server), "boat-bx_x  wss://box  connected  macos");
        server.os = None;
        assert_eq!(line(&server), "boat-bx_x  wss://box  connected", "an older server says neither");
    }

    #[test]
    fn warns_only_about_unfinished_tasks() {
        let mut server = ServerSummary {
            id: "a1".into(),
            name: "vps".into(),
            address: "root@box".into(),
            status: "off".into(),
            error: None,
            unfinished: Vec::new(),
            os: None,
            sandbox: None,
        };
        assert_eq!(unfinished_warning(&server), None);
        server.unfinished = vec!["Fix login".into(), "Ship docs".into()];
        let warning = unfinished_warning(&server).unwrap();
        assert!(warning.starts_with("Warning: 2 tasks on vps"), "{warning}");
        assert!(warning.contains("\"Fix login\", \"Ship docs\""), "{warning}");
    }

    #[test]
    fn rename_connect_and_disconnect_parse() {
        let MachineCommand::Rename(rename) = machine(&["rename", "vps", ""]) else { panic!() };
        assert_eq!((rename.name.as_str(), rename.new_name.as_str()), ("vps", ""));
        assert!(matches!(machine(&["connect", "vps"]), MachineCommand::Connect(Named { name }) if name == "vps"));
        assert!(matches!(machine(&["disconnect", "vps"]), MachineCommand::Disconnect(_)));
    }
}
