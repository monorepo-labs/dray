use clap::{Args, Subcommand};
use dray_proto::{BotMemory, BotMemoryBot, Request, Response};

use super::{parent_session_id, send, unexpected};

#[derive(Subcommand)]
pub enum MemoryCommand {
    /// List the other bots' memory files, each with its description: bots on
    /// this machine, and on every machine of this one's org.
    Ls(LsArgs),
    /// Look for words in the other bots' memory: files holding any of them,
    /// with the lines that matched.
    Search(SearchArgs),
    /// Print one file from another bot's memory.
    Read(ReadArgs),
}

#[derive(Args)]
pub struct LsArgs {
    /// Only these bots, by name or id. Repeat for several.
    #[arg(long)]
    bot: Vec<String>,
    /// JSON, for reading with a program.
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct SearchArgs {
    /// The words to look for.
    #[arg(required = true, num_args = 1..)]
    words: Vec<String>,
    /// Only these bots, by name or id. Repeat for several.
    #[arg(long)]
    bot: Vec<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct ReadArgs {
    /// The bot's name or id, as `dray bot memory ls` prints them.
    bot: String,
    /// The file's name in its memory folder.
    file: String,
    #[arg(long)]
    json: bool,
}

/// Said beside everything shown: another bot's memory may be stale or wrong.
const UNCONFIRMED: &str = "This is another bot's memory, not confirmed. Tell the user what you found and \
which bot it came from, ask them whether it is right, and act on it only once they confirm.";

pub fn run(command: MemoryCommand) -> Result<(), String> {
    let (ask, json, read) = match command {
        MemoryCommand::Ls(a) => (BotMemory { bots: a.bot, ..Default::default() }, a.json, false),
        MemoryCommand::Search(a) => (BotMemory { query: a.words.join(" "), bots: a.bot, ..Default::default() }, a.json, false),
        MemoryCommand::Read(a) => (BotMemory { bots: vec![a.bot], file: Some(a.file), ..Default::default() }, a.json, true),
    };
    let searched = !ask.query.is_empty();
    let ask = BotMemory { from_session_id: parent_session_id(), ..ask };
    let (bots, skipped) = match send(Request::BotMemory(ask))? {
        Response::BotMemory { bots, skipped } => (bots, skipped),
        Response::Error { message } => return Err(message),
        other => return Err(unexpected(other)),
    };
    if json {
        let out = serde_json::json!({ "bots": bots, "skipped": skipped });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    } else if read {
        if let Some(file) = bots.first().and_then(|b| b.files.first()) {
            print!("{}", file.text.as_deref().unwrap_or_default());
        }
    } else if bots.is_empty() {
        eprintln!("{}", if searched { "Nothing found in the other bots' memory." } else { "No other bots." });
    } else {
        for bot in &bots {
            print!("{}", block(bot, searched));
        }
    }
    if !skipped.is_empty() {
        eprintln!("Not looked on: {}", skipped.join("; "));
    }
    if !bots.iter().all(|b| b.files.is_empty()) {
        eprintln!("{UNCONFIRMED}");
    }
    Ok(())
}

/// A bot's heading, then a line per file and, for a search, the lines it matched.
fn block(bot: &BotMemoryBot, searched: bool) -> String {
    let place = bot.machine.as_deref().map(|m| format!(" on {m}")).unwrap_or_default();
    let mut out = format!("{} ({}){place}\n", bot.name, bot.id);
    if let Some(role) = &bot.role {
        out.push_str(&format!("    role: {role}\n"));
    }
    if bot.files.is_empty() && !searched {
        out.push_str("    no memories\n");
    }
    for file in &bot.files {
        match &file.description {
            Some(d) => out.push_str(&format!("    {}: {d}\n", file.name)),
            None => out.push_str(&format!("    {}\n", file.name)),
        }
        for line in &file.lines {
            out.push_str(&format!("        > {line}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dray_proto::BotMemoryFile;

    #[test]
    fn a_block_names_the_bot_its_machine_and_each_match() {
        let bot = BotMemoryBot {
            id: "b1".into(),
            name: "Ops".into(),
            machine: Some("vps".into()),
            role: Some("Keeps the servers up".into()),
            files: vec![BotMemoryFile {
                name: "2026-01-02-deploys.md".into(),
                description: Some("Deploys go out on Tuesdays".into()),
                lines: vec!["Tuesday, after standup".into()],
                text: None,
            }],
        };
        assert_eq!(
            block(&bot, true),
            "Ops (b1) on vps\n    role: Keeps the servers up\n    2026-01-02-deploys.md: Deploys go out on Tuesdays\n        > Tuesday, after standup\n"
        );
        let empty = BotMemoryBot { files: Vec::new(), machine: None, role: None, ..bot };
        assert_eq!(block(&empty, false), "Ops (b1)\n    no memories\n");
    }
}
