use clap::{Args, Subcommand};
use dray_proto::{AddLink, LinkRef, LinkSummary, Request, Response, RoutineScope};

use super::{parent_session_id, send, unexpected};

#[derive(Subcommand)]
pub enum LinkCommand {
    /// File a link in this bot's Library, such as a dashboard or page you
    /// made, so the user finds it again. The bot's docs/ folder is listed
    /// there on its own; this is for what lives at a URL.
    Add(AddArgs),
    /// List this bot's links.
    Ls(LsArgs),
    /// Remove a link, by id or URL.
    Rm(RmArgs),
}

#[derive(Args)]
pub struct AddArgs {
    /// The URL. A bare host:port gets http://.
    url: String,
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
    /// The link's id, or its URL.
    link: String,
    /// The bot's name or id. The calling bot's own without it.
    #[arg(long)]
    bot: Option<String>,
}

/// Why `--machine` cannot carry `command`, or `None` where it can.
pub fn machine_refusal(command: &LinkCommand) -> Option<String> {
    let bot = match command {
        LinkCommand::Add(a) => &a.bot,
        LinkCommand::Ls(a) => &a.bot,
        LinkCommand::Rm(a) => &a.bot,
    };
    bot.is_none().then(|| {
        "bot link with --machine needs --bot: without it the link goes to the calling bot, which is on this machine"
            .into()
    })
}

pub fn run(command: LinkCommand) -> Result<(), String> {
    let from_session_id = parent_session_id();
    match command {
        LinkCommand::Add(args) => {
            let request = Request::AddLink(AddLink { bot: args.bot, from_session_id, url: args.url, title: args.title });
            let link = answered(send(request)?)?;
            println!("{}", link.id);
            eprintln!("Filed {} in {}'s Library.", link.url, link.bot);
            Ok(())
        }
        LinkCommand::Ls(args) => match send(Request::ListLinks(RoutineScope { bot: args.bot, from_session_id }))? {
            Response::Links { links } => {
                if args.json {
                    println!("{}", serde_json::to_string_pretty(&links).unwrap_or_default());
                } else if links.is_empty() {
                    eprintln!("No links.");
                } else {
                    for link in &links {
                        println!("{}", line(link));
                    }
                }
                Ok(())
            }
            Response::Error { message } => Err(message),
            other => Err(unexpected(other)),
        },
        LinkCommand::Rm(args) => {
            let link = answered(send(Request::RemoveLink(LinkRef { link: args.link, bot: args.bot, from_session_id }))?)?;
            eprintln!("Removed {}.", link.url);
            Ok(())
        }
    }
}

fn answered(response: Response) -> Result<LinkSummary, String> {
    match response {
        Response::Link { link } => Ok(link),
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn line(link: &LinkSummary) -> String {
    match &link.title {
        Some(title) => format!("{}  {}  {title}", link.id, link.url),
        None => format!("{}  {}", link.id, link.url),
    }
}
