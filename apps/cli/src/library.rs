use std::path::Path;

use clap::{Args, Subcommand};
use dray_proto::{AddLibraryItem, LibraryItemRef, LibraryItemSummary, Request, Response, RoutineScope};

use super::{parent_session_id, send, unexpected, MACHINE};

#[derive(Subcommand)]
pub enum LibraryCommand {
    /// File something the user will come back to in this bot's Library: a
    /// link, such as a dashboard or a page you host, or a file anywhere on
    /// this machine, such as a report, an image or a video. Documents, images
    /// and videos you put in your docs/ folder are listed there on their own.
    Add(AddArgs),
    /// List this bot's Library: its docs and what was filed.
    Ls(LsArgs),
    /// Take a filed link or file out of the Library, by id, URL or path.
    /// The file itself is left alone.
    Rm(RmArgs),
}

#[derive(Args)]
pub struct AddArgs {
    /// A URL (a bare host:port gets http://), or a file's path.
    target: String,
    /// A short name the user will recognise, like "Weekly review dashboard".
    #[arg(long)]
    title: Option<String>,
    /// The bot's name or id. The calling bot's own without it.
    #[arg(long)]
    bot: Option<String>,
}

#[derive(Args)]
pub struct LsArgs {
    /// The bot's name or id. The calling bot's own without it.
    #[arg(long)]
    bot: Option<String>,
    /// One JSON array, for reading with a program.
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct RmArgs {
    /// The item's id, URL or path.
    item: String,
    /// The bot's name or id. The calling bot's own without it.
    #[arg(long)]
    bot: Option<String>,
}

/// Why `--machine` cannot carry `command`, or `None` where it can.
pub fn machine_refusal(command: &LibraryCommand) -> Option<String> {
    let bot = match command {
        LibraryCommand::Add(a) => &a.bot,
        LibraryCommand::Ls(a) => &a.bot,
        LibraryCommand::Rm(a) => &a.bot,
    };
    bot.is_none().then(|| {
        "bot library with --machine needs --bot: without it the item goes to the calling bot, which is on this \
         machine"
            .into()
    })
}

/// A path that exists here goes absolute, since the server resolves nothing
/// against the caller's directory. Across `--machine` the path names the far
/// side's file, so it goes as typed.
fn resolve(target: &str) -> String {
    if MACHINE.get().is_some() || target.contains("://") {
        return target.to_string();
    }
    match std::fs::canonicalize(Path::new(target)) {
        Ok(path) => path.to_string_lossy().into_owned(),
        Err(_) => target.to_string(),
    }
}

pub fn run(command: LibraryCommand) -> Result<(), String> {
    let from_session_id = parent_session_id();
    match command {
        LibraryCommand::Add(args) => {
            let target = resolve(&args.target);
            let request = Request::AddLibraryItem(AddLibraryItem { bot: args.bot, from_session_id, target, title: args.title });
            let item = answered(send(request)?)?;
            println!("{}", item.id.as_deref().unwrap_or_default());
            eprintln!("Filed {} in {}'s Library.", item.target, item.bot);
            Ok(())
        }
        LibraryCommand::Ls(args) => match send(Request::ListLibrary(RoutineScope { bot: args.bot, from_session_id }))? {
            Response::LibraryItems { items } => {
                if args.json {
                    println!("{}", serde_json::to_string_pretty(&items).unwrap_or_default());
                } else if items.is_empty() {
                    eprintln!("Nothing in the Library.");
                } else {
                    for item in &items {
                        println!("{}", line(item));
                    }
                }
                Ok(())
            }
            Response::Error { message } => Err(message),
            other => Err(unexpected(other)),
        },
        LibraryCommand::Rm(args) => {
            let item = resolve(&args.item);
            let item =
                answered(send(Request::RemoveLibraryItem(LibraryItemRef { item, bot: args.bot, from_session_id }))?)?;
            eprintln!("Took {} out of the Library.", item.target);
            Ok(())
        }
    }
}

fn answered(response: Response) -> Result<LibraryItemSummary, String> {
    match response {
        Response::LibraryItem { item } => Ok(item),
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// One item per line: id (a dash for a doc, which is listed, not filed),
/// kind, target, then its title.
fn line(item: &LibraryItemSummary) -> String {
    let id = item.id.as_deref().unwrap_or("-");
    let title = item.title.as_deref().map(|t| format!("  {t}")).unwrap_or_default();
    format!("{id:<10}  {:<4}  {}{title}", item.kind, item.target)
}
