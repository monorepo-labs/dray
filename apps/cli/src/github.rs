//! `dray github`: a Dray Cloud machine's GitHub token, for git and `gh` alone
//! (#1792). Hidden: `dray-serve` points git's credential helper and its `gh`
//! shim here, and the token lives in the server's memory, never on disk.

use clap::Subcommand;
use dray_proto::{GithubRepoToken, Request, Response};
use std::io::Read;

use crate::{send, unexpected};

#[derive(Subcommand)]
pub enum GithubCommand {
    /// Print this machine's GitHub token: a task's, minted for its one repo;
    /// a bot's, for the repo `--repo` names.
    Token {
        #[arg(long)]
        repo: Option<String>,
    },
    /// Git's credential helper protocol: `get` answers github.com over HTTPS,
    /// `store` and `erase` do nothing.
    Credential { operation: String },
}

/// `dray github token|credential`, asked of this machine's own server alone.
pub fn run(command: GithubCommand) -> Result<(), String> {
    match command {
        GithubCommand::Token { repo } => {
            let (token, _) = token(repo)?;
            println!("{token}");
            Ok(())
        }
        GithubCommand::Credential { operation } => {
            let mut input = String::new();
            // Read whole even where unused, so git never writes into a closed pipe.
            std::io::stdin().read_to_string(&mut input).map_err(|e| e.to_string())?;
            if operation != "get" {
                return Ok(());
            }
            match answer(&input, |repo| token(repo)) {
                Ok(out) => print!("{out}"),
                // Said and left empty, so git goes on to whatever else it has.
                Err(e) => eprintln!("dray: {e}"),
            }
            Ok(())
        }
    }
}

/// A bot's machine is asked per repo; a task's answers its one either way.
fn token(repo: Option<String>) -> Result<(String, u64), String> {
    let request = match repo {
        Some(repo) => Request::GithubRepoToken(GithubRepoToken { repo }),
        None => Request::GithubToken,
    };
    match send(request)? {
        Response::GithubToken { token, expires_at } => Ok((token, expires_at)),
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// The helper's answer to a `get`: the token for github.com over HTTPS, and
/// nothing for any other host, where `token` is never asked. Git sends the
/// repo's path (`useHttpPath`), which a bot's machine needs to pick a token.
fn answer(input: &str, token: impl FnOnce(Option<String>) -> Result<(String, u64), String>) -> Result<String, String> {
    let field = |name: &str| {
        input.lines().take_while(|l| !l.is_empty()).find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
    };
    if field("protocol") != Some("https") || field("host") != Some("github.com") {
        return Ok(String::new());
    }
    let repo = field("path").map(|p| p.trim_end_matches('/').trim_end_matches(".git").to_string()).filter(|p| p.matches('/').count() == 1);
    let (token, expires_at) = token(repo)?;
    // The expiry lets git 2.41+ drop a cached copy before GitHub would.
    Ok(format!("username=x-access-token\npassword={token}\npassword_expiry_utc={expires_at}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_github_over_https_alone() {
        let asked_for = std::cell::RefCell::new(None);
        let got = answer("protocol=https\nhost=github.com\npath=acme/app.git\n", |repo| {
            *asked_for.borrow_mut() = repo;
            Ok(("ghs_x".into(), 1700000000))
        });
        assert_eq!(got.unwrap(), "username=x-access-token\npassword=ghs_x\npassword_expiry_utc=1700000000\n");
        assert_eq!(asked_for.borrow().as_deref(), Some("acme/app"), "the repo rides along for a bot's machine");
        for other in [
            "protocol=https\nhost=gitlab.com\n",
            "protocol=http\nhost=github.com\n",
            "protocol=https\nhost=github.com.evil.example\n",
            "protocol=https\nhost=github.com:8443\n",
            "",
        ] {
            let asked = std::cell::Cell::new(false);
            let got = answer(other, |_| {
                asked.set(true);
                Ok(("ghs_x".into(), 0))
            });
            assert_eq!(got.unwrap(), "", "{other:?}");
            assert!(!asked.get(), "asked the server for {other:?}");
        }
    }

    #[test]
    fn a_refusal_is_passed_on() {
        let got = answer("protocol=https\nhost=github.com\n", |repo| {
            assert_eq!(repo, None, "no path, no repo");
            Err("Dray Cloud refused a GitHub token: nope".into())
        });
        assert_eq!(got.unwrap_err(), "Dray Cloud refused a GitHub token: nope");
    }
}
