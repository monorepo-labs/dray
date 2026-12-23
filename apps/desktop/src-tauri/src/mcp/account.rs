//! The assistants connected to the signed-in Dray account, for Settings. They
//! are drayhq.com's to keep: a connection belongs to a person and spans every
//! server they have, so nothing about it is stored here.

use reqwest::Method;
use serde_json::{json, Value};

use crate::dray_account::site_call;

/// `{ url, assistants, servers }`: the address to connect to, who is
/// connected, and every server there is to pick. `not_found` from a site that
/// runs no MCP service, `signed_out` with no account.
pub async fn assistants() -> Result<Value, String> {
    site_call(Method::GET, "mcp/assistants", None).await
}

fn one(id: &str) -> Result<String, String> {
    let plain = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    plain.then(|| format!("mcp/assistants/{id}")).ok_or_else(|| format!("not an assistant: {id}"))
}

/// Which servers one reaches from its next call on: `"any"`, or the ids ticked.
pub async fn set_servers(id: &str, servers: Value) -> Result<(), String> {
    site_call(Method::PATCH, &one(id)?, Some(json!({ "servers": servers }))).await.map(drop)
}

/// Signs one out everywhere.
pub async fn sign_out(id: &str) -> Result<(), String> {
    site_call(Method::DELETE, &one(id)?, None).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_never_reaches_past_the_assistants() {
        assert_eq!(one("abc-1_Z").unwrap(), "mcp/assistants/abc-1_Z");
        for id in ["", "..", "a/b", "a?x=1", "%2e%2e"] {
            assert!(one(id).is_err(), "{id}");
        }
    }
}
