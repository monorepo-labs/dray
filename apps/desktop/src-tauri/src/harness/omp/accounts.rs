//! omp's sign-ins, asked of a throwaway omp over its RPC.
//!
//! omp keeps credentials encrypted in its own `agent.db`, so nothing here
//! reads a file: `get_login_providers` says which providers are signed in,
//! `get_logout_accounts` lists each one's stored credentials, and `logout`
//! removes one. Signing in is `omp login` in the reader's terminal, which asks
//! for the provider and opens its browser flow or takes a key.

use crate::accounts::{Account, AccountState};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::process::Stdio;
use tokio::io::AsyncWriteExt;

use crate::harness::pi::{rpc::PiClient, rpc::HANDSHAKE_TIMEOUT, shutdown};

/// One row per signed-in provider.
pub async fn rows() -> Result<Vec<Account>> {
    let (mut child, client) = match super::spawn_probe(None, "sign-ins").await {
        Err(error) if error.downcast_ref::<super::NoModel>().is_some_and(|none| !none.locked) => return Ok(Vec::new()),
        spawned => spawned?,
    };
    let rows = read_rows(&client).await;
    shutdown(&mut child, &client).await;
    rows
}

async fn read_rows(client: &PiClient) -> Result<Vec<Account>> {
    let listed = client.request_within("get_login_providers", Value::Null, HANDSHAKE_TIMEOUT).await?;
    let mut rows = Vec::new();
    for provider in signed_in(&listed) {
        let accounts = client
            .request("get_logout_accounts", json!({"providerId": provider.0}))
            .await
            .map(|data| data["accounts"].as_array().cloned().unwrap_or_default())
            .unwrap_or_default();
        rows.push(row(provider.0, provider.1, &accounts));
    }
    Ok(rows)
}

/// `(id, name)` of every provider omp says is authenticated.
fn signed_in(listed: &Value) -> Vec<(String, String)> {
    listed["providers"]
        .as_array()
        .map(|providers| {
            providers
                .iter()
                .filter(|p| p["authenticated"] == true)
                .filter_map(|p| {
                    let id = p["id"].as_str()?.to_string();
                    let name = p["name"].as_str().unwrap_or(&id).to_string();
                    Some((id, name))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A provider with no stored credential is signed in by an environment
/// variable or omp's config, which a sign-out here cannot reach.
fn row(id: String, name: String, accounts: &[Value]) -> Account {
    let first = accounts.first();
    Account {
        label: name,
        provider: Some(id),
        state: AccountState::LoggedIn,
        auth_type: first.and_then(|a| a["type"].as_str()).map(|kind| match kind {
            "oauth" => "OAuth".to_string(),
            "api_key" | "apiKey" => "API key".to_string(),
            other => other.to_string(),
        }),
        detail: match first {
            Some(account) => account["label"].as_str().filter(|l| !l.is_empty()).map(str::to_string),
            None => Some("From an environment variable or omp's config".to_string()),
        },
        can_sign_out: first.is_some(),
        can_change_method: false,
        signs_in_elsewhere: false,
    }
}

/// Removes every credential omp stores for `provider`.
pub async fn sign_out(provider: &str) -> Result<()> {
    let (mut child, client) = super::spawn_probe(None, "sign-ins").await?;
    let result = async {
        let listed = client
            .request_within("get_logout_accounts", json!({"providerId": provider}), HANDSHAKE_TIMEOUT)
            .await?;
        let ids: Vec<u64> = listed["accounts"]
            .as_array()
            .map(|a| a.iter().filter_map(|a| a["credentialId"].as_u64()).collect())
            .unwrap_or_default();
        anyhow::ensure!(!ids.is_empty(), "omp stores no credential for {provider}");
        for id in ids {
            client.request("logout", json!({"providerId": provider, "credentialId": id})).await?;
        }
        Ok(())
    }
    .await;
    shutdown(&mut child, &client).await;
    super::models::forget();
    result
}

/// Saves an API key for `provider` into omp's store with `omp auth import -`,
/// the key going over stdin and never onto a command line.
pub async fn set_key(provider: &str, key: &str) -> Result<()> {
    let bin = crate::binpath::omp().await;
    let mut child = crate::binpath::command(&bin)
        .args(["auth", "import", "-"])
        .env("PATH", crate::harness::agent_path(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("couldn't run omp")?;
    let body = json!({
        "version": 1,
        "credentials": [{"provider": provider, "credential": {"type": "api_key", "key": key}}],
    });
    {
        let mut stdin = child.stdin.take().context("couldn't reach omp's stdin")?;
        stdin.write_all(body.to_string().as_bytes()).await?;
    }
    let output = tokio::time::timeout(std::time::Duration::from_secs(30), child.wait_with_output())
        .await
        .context("omp took too long to take the key")??;
    anyhow::ensure!(
        output.status.success(),
        "omp refused the key: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    super::models::forget();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_the_authenticated_providers() {
        let listed = json!({"providers": [
            {"id": "google", "name": "Gemini API key", "available": true, "authenticated": false},
            {"id": "vercel-ai-gateway", "name": "Vercel AI Gateway", "available": true, "authenticated": true},
        ]});
        assert_eq!(signed_in(&listed), vec![("vercel-ai-gateway".to_string(), "Vercel AI Gateway".to_string())]);
    }

    #[test]
    fn an_unstored_credential_cannot_be_signed_out_here() {
        let row_from_env = row("x".into(), "X".into(), &[]);
        assert!(!row_from_env.can_sign_out);
        let stored = row("x".into(), "X".into(), &[json!({"credentialId": 1, "type": "api_key", "label": "key …abcd"})]);
        assert!(stored.can_sign_out);
        assert_eq!(stored.auth_type.as_deref(), Some("API key"));
    }
}
