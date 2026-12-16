//! Notes a failed command for this machine's Dray server to report (#2240).
//!
//! The CLI holds no PostHog client and makes no request of its own: it
//! appends one line to `cli-failures.jsonl` in the server's home, and the
//! server reads it within two minutes and reports it as an `error`, under its
//! own opt-out, or holds it for the reader's app where it has no key. A
//! `dray setup` failing has no server up yet, so a file waits for one where a
//! socket call could not.
//!
//! A line holds the command's name as clap knows it (`session new`), a
//! closed reason and the CLI's version. Never the error's text, an argument
//! or a path.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// Why the last request to the server failed, set where it failed; `None`
/// once one succeeds, so a later local refusal reads `other`.
static LAST: Mutex<Option<&'static str>> = Mutex::new(None);

/// Past this the file is left alone: a server that never reads it is not a
/// reason to fill the disk.
const MAX_BYTES: u64 = 64 * 1024;

/// Notes why a request failed: `unreachable`, `refused`, `protocol`…
pub fn noted(reason: &'static str) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(reason);
}

/// A request answered as asked.
pub fn cleared() {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The subcommand path clap parsed, `sandbox base build`, three deep at
/// most: names declared in this binary, never an argument.
pub fn command_path(matches: &clap::ArgMatches) -> String {
    let mut names = Vec::new();
    let mut at = matches;
    while let Some((name, sub)) = at.subcommand() {
        names.push(name);
        if names.len() == 3 {
            break;
        }
        at = sub;
    }
    names.join(" ")
}

/// Notes `command` failing, with the reason its last request left.
pub fn failed(command: &str) {
    // The git credential helper on a Cloud machine answers "none" by failing,
    // which is its protocol and nothing broken.
    if command.is_empty() || command.starts_with("github") {
        return;
    }
    let reason = LAST.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or("other");
    write(serde_json::json!({ "kind": "cli_failed", "command": command, "reason": reason }));
}

/// Notes `dray server install` failing to install `tool` (`gh`, `claude`…).
pub fn install_failed(tool: &str, reason: &'static str) {
    write(serde_json::json!({ "kind": "cli_install", "command": "server install", "tool": tool, "reason": reason }));
}

/// Appends one line, unless reporting is off here. Best effort: a CLI that
/// failed its command never fails again over counting it.
fn write(line: serde_json::Value) {
    if let Some(home) = home() {
        write_in(&home, line);
    }
}

/// [`write`] into `home`, split out so a test can name one.
fn write_in(home: &std::path::Path, mut line: serde_json::Value) {
    if opted_out(home) {
        return;
    }
    // A first `dray server install` fails before any server made the home,
    // so it is made here, owner-only as the server makes it. Never where
    // `~/.automedon` waits beside it: the server moves that into a `.dray`
    // that is absent only, and the note is not worth the reader's history.
    if !home.exists() && home.with_file_name(".automedon").exists() {
        return;
    }
    let mut dir = std::fs::DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    if dir.create(home).is_err() {
        return;
    }
    line["cli_version"] = env!("CARGO_PKG_VERSION").into();
    let path = home.join("cli-failures.jsonl");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        return;
    }
    let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    let _ = writeln!(file, "{line}");
}

/// The home of the server this CLI talks to: the directory of the socket
/// `DRAY_ENDPOINT` names, as a dev app hands its agents, else `DRAY_HOME`
/// or `~/.dray`. An endpoint that is no socket path (a URL) falls back.
fn home() -> Option<PathBuf> {
    let socket = dray_proto::endpoint().map(PathBuf::from).filter(|p| p.ends_with(dray_proto::SOCKET_NAME));
    let socket = socket.or_else(dray_proto::socket_path)?;
    socket.parent().map(PathBuf::from)
}

/// `DRAY_NO_ANALYTICS`, or Settings' switch off in that home's
/// `settings.json`, the app's own opt-out. The server reads both again.
fn opted_out(home: &std::path::Path) -> bool {
    if std::env::var_os("DRAY_NO_ANALYTICS").is_some() {
        return true;
    }
    let settings = std::fs::read_to_string(home.join("settings.json")).unwrap_or_default();
    serde_json::from_str::<serde_json::Value>(&settings).is_ok_and(|s| s["analyticsEnabled"] == false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};

    #[derive(Parser)]
    struct Cli {
        #[command(subcommand)]
        command: Top,
    }

    #[derive(Subcommand)]
    enum Top {
        Session {
            #[command(subcommand)]
            command: Session,
        },
        Ls,
    }

    #[derive(Subcommand)]
    enum Session {
        New { prompt: String },
    }

    /// Names come from the declared commands; the prompt never rides along.
    #[test]
    fn the_path_is_subcommand_names_alone() {
        let path = |args: &[&str]| {
            let matches = Cli::command().get_matches_from(args);
            let _ = Cli::from_arg_matches(&matches).unwrap();
            command_path(&matches)
        };
        assert_eq!(path(&["dray", "session", "new", "fix the /secret/path"]), "session new");
        assert_eq!(path(&["dray", "ls"]), "ls");
    }

    /// A first `dray server install` has no home yet; the note still lands.
    #[test]
    fn a_note_makes_its_home() {
        let home = std::env::temp_dir().join(format!("dray-report-{}", std::process::id())).join("fresh");
        let _ = std::fs::remove_dir_all(&home);
        write_in(&home, serde_json::json!({ "kind": "cli_install", "command": "server install", "tool": "gh", "reason": "needs_admin" }));
        let text = std::fs::read_to_string(home.join("cli-failures.jsonl")).unwrap();
        assert!(text.contains(r#""tool":"gh""#) && text.contains(r#""cli_version""#));
        let _ = std::fs::remove_dir_all(home.parent().unwrap());
    }

    /// A home the server has yet to move `~/.automedon` into stays absent.
    #[test]
    fn a_note_leaves_a_legacy_home_to_the_server() {
        let root = std::env::temp_dir().join(format!("dray-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".automedon")).unwrap();
        write_in(&root.join(".dray"), serde_json::json!({ "kind": "cli_failed", "command": "ls", "reason": "unreachable" }));
        assert!(!root.join(".dray").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_last_request_names_the_reason() {
        noted("unreachable");
        assert_eq!(*LAST.lock().unwrap(), Some("unreachable"));
        cleared();
        assert_eq!(*LAST.lock().unwrap(), None);
    }
}
