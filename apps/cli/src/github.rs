//! `dray github`: a Dray Cloud machine's GitHub token, for git and `gh` alone
//! (#1792). Hidden: `dray-serve` points git's credential helper and its `gh`
//! shim here, and the token lives in the server's memory, never on disk.

use clap::Subcommand;
use dray_proto::{Request, Response};
use std::io::Read;

use crate::{send, unexpected};

#[derive(Subcommand)]
pub enum GithubCommand {
    /// Print this machine's GitHub token, minted for its one repo.
    Token,
    /// Git's credential helper protocol: `get` answers github.com over HTTPS,
    /// `store` and `erase` do nothing.
    Credential { operation: String },
}

/// `dray github token|credential`, asked of this machine's own server alone.
pub fn run(command: GithubCommand) -> Result<(), String> {
    match command {
        GithubCommand::Token => {
            let (token, _) = token()?;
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
            match answer(&input, token) {
                Ok(out) => print!("{out}"),
                // Said and left empty, so git goes on to whatever else it has.
                Err(e) => eprintln!("dray: {e}"),
            }
            Ok(())
        }
    }
}

fn token() -> Result<(String, u64), String> {
    match send(Request::GithubToken)? {
        Response::GithubToken { token, expires_at } => Ok((token, expires_at)),
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// The helper's answer to a `get`: the token for github.com over HTTPS, and
/// nothing for any other host, where `token` is never asked.
fn answer(input: &str, token: impl FnOnce() -> Result<(String, u64), String>) -> Result<String, String> {
    let field = |name: &str| {
        input.lines().take_while(|l| !l.is_empty()).find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
    };
    if field("protocol") != Some("https") || field("host") != Some("github.com") {
        return Ok(String::new());
    }
    let (token, expires_at) = token()?;
    // The expiry lets git 2.41+ drop a cached copy before GitHub would.
    Ok(format!("username=x-access-token\npassword={token}\npassword_expiry_utc={expires_at}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_github_over_https_alone() {
        let got = answer("protocol=https\nhost=github.com\npath=acme/app.git\n", || Ok(("ghs_x".into(), 1700000000)));
        assert_eq!(got.unwrap(), "username=x-access-token\npassword=ghs_x\npassword_expiry_utc=1700000000\n");
        for other in [
            "protocol=https\nhost=gitlab.com\n",
            "protocol=http\nhost=github.com\n",
            "protocol=https\nhost=github.com.evil.example\n",
            "protocol=https\nhost=github.com:8443\n",
            "",
        ] {
            let asked = std::cell::Cell::new(false);
            let got = answer(other, || {
                asked.set(true);
                Ok(("ghs_x".into(), 0))
            });
            assert_eq!(got.unwrap(), "", "{other:?}");
            assert!(!asked.get(), "asked the server for {other:?}");
        }
    }

    #[test]
    fn a_refusal_is_passed_on() {
        let got = answer("protocol=https\nhost=github.com\n", || Err("Dray Cloud refused a GitHub token: nope".into()));
        assert_eq!(got.unwrap_err(), "Dray Cloud refused a GitHub token: nope");
    }
}
