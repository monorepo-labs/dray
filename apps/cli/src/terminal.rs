//! `dray terminal`: read and drive the session's terminal tab (#1988). The
//! shell runs on the session's machine, in its directory, and the user sees
//! every keystroke. A verb opens it where none runs.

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
    /// The terminal at the machine's home directory, not the session's own.
    #[arg(long, global = true)]
    home: bool,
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
}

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
    };
    match send(Request::Terminal(TerminalRequest { session_id, home: args.home, action }))? {
        Response::Terminal { output } => {
            if !output.is_empty() {
                println!("{output}");
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}
