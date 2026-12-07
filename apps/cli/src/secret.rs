//! `dray secret`: ask the user for a token or password through a private card
//! in the chat, take a card back, and read one the user handed over. Saved
//! secrets sit sealed in the server's vault (#1876), so the agent learns a
//! grant, and `dray secret get` is the one way a value comes out: through the
//! server, onto this command's stdout, never into a file.

use std::io::Write;

use clap::{Args, Subcommand};
use dray_proto::{CancelSecret, GetSecret, Request, RequestSecret, Response, SecretAsked};

use crate::{parent_session_id, send, unexpected};

#[derive(Subcommand)]
pub enum SecretCommand {
    /// Ask the user for a secret through a masked card in this chat, never in
    /// chat itself. Name several that belong together, like an account id and
    /// its key, to ask in one card. Returns at once: end your turn, and the
    /// answer reaches you as a message naming the grant `get` reads each by.
    Request(RequestArgs),
    /// Take back this chat's open card for NAME once you no longer need it, as
    /// when you found another way in. The card closes everywhere and no answer
    /// comes. Only this session's own cards.
    Cancel(NameArg),
    /// Print a secret's value, with no newline: a grant the user's answer gave
    /// you, or the name of a saved one agents may use without asking. Use it
    /// inside the command that needs it, like NAME="$(dray secret get GRANT)" cmd.
    Get(GrantArg),
    /// List the secrets saved on this machine, by name.
    Ls,
}

#[derive(Args)]
pub struct RequestArgs {
    /// What you call it, like GITHUB_TOKEN: letters, digits and _. Several
    /// names share one card, a field each.
    #[arg(required = true, num_args = 1..)]
    names: Vec<String>,
    /// Why you need it, in one sentence the user reads before pasting.
    #[arg(long)]
    reason: String,
    /// The card's heading, where it should read better than the name.
    #[arg(long)]
    label: Option<String>,
    /// Where the user makes or finds one, like a tokens settings page.
    #[arg(long)]
    url: Option<String>,
}

#[derive(Args)]
pub struct NameArg {
    name: String,
}

#[derive(Args)]
pub struct GrantArg {
    /// A grant like GH_TOKEN-3f2a…, or a saved name agents may use without asking.
    grant: String,
}

/// `dray secret request|cancel|get|ls`, against the server named by the socket.
pub fn run(command: SecretCommand) -> Result<(), String> {
    match command {
        SecretCommand::Request(args) => request(args),
        SecretCommand::Cancel(args) => cancel(args.name),
        SecretCommand::Get(args) => match send(Request::GetSecret(GetSecret { grant: args.grant }))? {
            Response::SecretValue { value } => {
                let mut out = std::io::stdout().lock();
                out.write_all(value.as_bytes()).and_then(|()| out.flush()).map_err(|e| e.to_string())
            }
            Response::Error { message } => Err(message),
            other => Err(unexpected(other)),
        },
        SecretCommand::Ls => match send(Request::ListSecrets)? {
            Response::Secrets { secrets } if secrets.is_empty() => {
                eprintln!("No secrets saved on this machine.");
                Ok(())
            }
            Response::Secrets { secrets } => {
                for secret in secrets {
                    let always = if secret.always { "  (used without asking)" } else { "" };
                    println!("{}{always}", secret.name);
                }
                Ok(())
            }
            Response::Error { message } => Err(message),
            other => Err(unexpected(other)),
        },
    }
}

/// How to read a grant, said once wherever one is handed over.
const USE: &str = "Read it inside the command that needs it, like NAME=\"$(dray secret get <grant>)\" <command>, or \
                   dray secret get <grant> | <command> for one that reads stdin. Never print, echo or copy the value.";

/// What the agent reads while the vault is locked: an Unlock vault card went up.
fn locked(names: &str) -> String {
    format!(
        "This machine's vault is locked, so Dray asked the user to unlock it in a card in this chat. End your turn now \
         and say you're waiting on it. Once it is unlocked your ask for {names} goes ahead: a card for the user, or, \
         for a secret agents may use without asking, a message naming its grant. Never ask for it in chat."
    )
}

fn request(args: RequestArgs) -> Result<(), String> {
    let session_id =
        parent_session_id().ok_or("run this from inside a Dray session: the card goes in its chat.")?;
    let mut names = args.names.into_iter();
    let name = names.next().unwrap_or_default();
    let ask = RequestSecret { session_id, name, more: names.collect(), label: args.label, reason: args.reason, url: args.url };
    match send(Request::RequestSecret(ask))? {
        Response::SecretsRequested { secrets, locked: true, .. } => {
            println!("{}", locked(&and(secrets.iter().map(|s| s.name.as_str()).collect())));
            Ok(())
        }
        Response::SecretsRequested { secrets, bot, .. } => {
            print!("{}", several_asked(&secrets, bot));
            Ok(())
        }
        Response::SecretRequested { name, locked: true, .. } => {
            println!("{}", locked(&name));
            Ok(())
        }
        Response::SecretRequested { name, grant: Some(grant), .. } => {
            println!(
                "{name} is saved on this machine and the user lets agents use it without asking, so no card went up. \
                 Its grant is {grant}. {USE}"
            );
            Ok(())
        }
        Response::SecretRequested { name, bot: true, .. } => {
            println!(
                "Asked the user for {name} in your bot's chat: your bot's machine keeps the secrets you use. End your turn \
                 now and say you're waiting on it. Their answer reaches you as a message: a grant to read it by with \
                 `dray secret get`, or that they declined. Never ask for it in chat."
            );
            Ok(())
        }
        Response::SecretRequested { name, replaced, .. } => {
            let again = if replaced { " It replaces the card you posted for it before." } else { "" };
            println!(
                "Asked the user for {name} in a private card in this chat.{again} End your turn now and say you're \
                 waiting on it. Their answer reaches you as a message: a grant to read it by with `dray secret get`, \
                 or that they declined. Never ask for it in chat."
            );
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn and(names: Vec<&str>) -> String {
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

/// What the agent reads of a request naming several: the ones handed over at
/// once by grant, and the card the rest went to.
fn several_asked(secrets: &[SecretAsked], bot: bool) -> String {
    let mut out = String::new();
    let used: Vec<&SecretAsked> = secrets.iter().filter(|s| s.grant.is_some()).collect();
    let carded: Vec<&str> = secrets.iter().filter(|s| s.grant.is_none()).map(|s| s.name.as_str()).collect();
    for secret in &used {
        let (name, grant) = (&secret.name, secret.grant.as_deref().unwrap_or_default());
        out += &format!("{name} is saved on this machine and the user lets agents use it without asking. Its grant is {grant}.\n");
    }
    if !used.is_empty() {
        out += USE;
        out += "\n";
    }
    if carded.is_empty() {
        return out;
    }
    let one = carded.len() == 1;
    let names = and(carded);
    let them = if one { "it" } else { "them" };
    let again = if secrets.iter().any(|s| s.replaced) { format!(" It replaces any card you posted for {them} before.") } else { String::new() };
    let card = if bot {
        "a card in your bot's chat: your bot's machine keeps the secrets you use"
    } else {
        "a private card in this chat"
    };
    let grants = if one { "a grant to read it by" } else { "a grant to read each by" };
    out += &format!(
        "Asked the user for {names} in {card}.{again} End your turn now and say you're waiting on it. Their answer \
         reaches you as one message: {grants} with `dray secret get`, or that they declined. Never ask for {them} in chat.\n"
    );
    out
}

fn cancel(name: String) -> Result<(), String> {
    let session_id =
        parent_session_id().ok_or("run this from inside a Dray session: it takes back that chat's own card.")?;
    match send(Request::CancelSecret(CancelSecret { session_id, name }))? {
        Response::SecretCancelled { name, withdrawn: true } => {
            println!("Took back the card for {name}. It is gone from the chat, and no answer will come for it.");
            Ok(())
        }
        Response::SecretCancelled { name, withdrawn: false } => {
            println!(
                "No card for {name} is open in this chat: it was answered, declined or taken back already, or never \
                 asked here. Nothing changed."
            );
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}
