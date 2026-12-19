//! `dray terminal`: read and drive the session's terminal tabs (#1988). Each
//! shell runs on the session's machine, in its directory, and the user sees
//! every keystroke. Unnamed, a step takes the first idle terminal, or opens a
//! new one where every one runs something, so it never types into the
//! reader's dev server; `--tab` names one, busy or not.

use clap::{Args, Subcommand};
use dray_proto::{Request, Response, TerminalAction, TerminalRequest};

use crate::{parent_session_id, send, unexpected};

#[derive(Args)]
pub struct TerminalArgs {
    #[command(subcommand)]
    command: TerminalCommand,
    /// The session whose terminal to drive. Defaults to the session running
    /// this command.
    #[arg(long, global = true)]
    session: Option<String>,
    /// The terminal by its tab's name ("Terminal 2"), busy or not: to read a
    /// dev server's output or press ctrl-c in it. A tab on another machine
    /// goes by the name `list` gives it ("Terminal on mac"). Without it a step
    /// uses the first idle terminal, or opens a new one where all are busy.
    #[arg(long, global = true, value_name = "NAME")]
    tab: Option<String>,
}

#[derive(Subcommand)]
enum TerminalCommand {
    /// Print the screen as the user sees it, or the last N lines with --lines.
    Read {
        /// Scrollback and screen together, the last N lines.
        #[arg(long, value_name = "N")]
        lines: Option<usize>,
    },
    /// Type a command, press Enter, and print its output once it goes quiet.
    Run {
        command: String,
        /// Stop waiting after this many seconds; the command keeps running.
        #[arg(long, default_value_t = 30)]
        timeout: u64,
    },
    /// Type text without pressing Enter, or with it where --enter.
    Type {
        text: String,
        #[arg(long)]
        enter: bool,
    },
    /// Press a key: enter, tab, esc, backspace, up, down, left, right,
    /// pageup, pagedown, or ctrl-<letter> (ctrl-c stops what runs).
    Press { key: String },
    /// Wait for text on screen, or for new output to go quiet, then print the screen.
    Wait {
        #[arg(long)]
        text: Option<String>,
        #[arg(long, default_value_t = 30)]
        timeout: u64,
    },
    /// List the session's terminals by tab name, each idle or what runs in it,
    /// those on other machines included.
    #[command(alias = "ls")]
    List,
}

/// Sends one `dray terminal` step to the session's terminal and prints its answer.
pub fn run(args: TerminalArgs) -> Result<(), String> {
    let session_id = args.session.or_else(parent_session_id).ok_or(
        "which session's terminal? Pass --session <id>, or run this from inside a Dray session.",
    )?;
    let action = match args.command {
        TerminalCommand::Read { lines } => TerminalAction::Read { lines },
        TerminalCommand::Run { command, timeout } => {
            TerminalAction::Run { command, timeout_ms: Some(timeout.saturating_mul(1000)) }
        }
        TerminalCommand::Type { text, enter } => TerminalAction::Type { text, enter },
        TerminalCommand::Press { key } => TerminalAction::Press { key },
        TerminalCommand::Wait { text, timeout } => TerminalAction::Wait { text, timeout_ms: Some(timeout.saturating_mul(1000)) },
        TerminalCommand::List => TerminalAction::List,
    };
    match send(Request::Terminal(TerminalRequest { session_id, action, tab: args.tab }))? {
        Response::Terminal { output, tab } => {
            // On stderr, so a command's output stays what it printed, and the
            // agent still learns which tab to name to come back to it.
            if let Some(tab) = tab {
                eprintln!("[{tab}]");
            }
            if !output.is_empty() {
                println!("{output}");
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}
