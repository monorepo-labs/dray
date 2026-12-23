//! Checking what drayhq.com signs: a server's ticket to the service, and the
//! service's permit to a server. Ed25519, against the site's published keys.

use std::{
    collections::HashMap,
    future::Future,
    time::{Duration, Instant},
};

use base64::Engine as _;
use serde_json::Value;
use tokio::sync::Mutex;

/// What a server shows the service to hold its line open.
pub const LINK: &str = "mcp-link";
/// What the service shows a server with each call.
pub const PERMIT: &str = "mcp-permit";

/// An unknown key id asks for the key set again, at most this often.
const REFETCH: Duration = Duration::from_secs(30);

fn b64(part: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(part).ok()
}

/// The id of the key a token says it was signed with.
pub fn kid(token: &str) -> Option<String> {
    let header: Value = serde_json::from_slice(&b64(token.split('.').next()?)?).ok()?;
    header["kid"].as_str().map(str::to_string)
}

/// A token's claims, unchecked: for a time of issue, never for trust.
pub fn peek(token: &str) -> Option<Value> {
    serde_json::from_slice(&b64(token.split('.').nth(1)?)?).ok()
}

/// A token's claims, once its signature, audience and expiry hold at `now`,
/// give or take `leeway` seconds. The issuer is not read: the key came from
/// the site, so the signature already says who issued it.
pub fn verify(token: &str, key: &[u8], audience: &str, now: i64, leeway: i64) -> Result<Value, &'static str> {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err("not a JWT");
    };
    let head: Value = serde_json::from_slice(&b64(header).ok_or("header")?).map_err(|_| "header")?;
    // Pinned, so a token naming another algorithm is never tried against this key.
    if head["alg"] != "EdDSA" {
        return Err("algorithm");
    }
    aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::ED25519, key)
        .verify(format!("{header}.{payload}").as_bytes(), &b64(signature).ok_or("signature")?)
        .map_err(|_| "signature")?;
    let claims: Value = serde_json::from_slice(&b64(payload).ok_or("payload")?).map_err(|_| "payload")?;
    let audience_ok = match &claims["aud"] {
        Value::String(aud) => aud == audience,
        Value::Array(auds) => auds.iter().any(|a| a == audience),
        _ => false,
    };
    if !audience_ok {
        return Err("audience");
    }
    if claims["exp"].as_i64().is_none_or(|exp| exp + leeway < now) {
        return Err("expired");
    }
    Ok(claims)
}

/// A site's keys, kept, and asked for again when a token names one that isn't
/// there, as after the site rotates.
#[derive(Default)]
pub struct Keys(Mutex<Option<(HashMap<String, Vec<u8>>, Instant)>>);

impl Keys {
    pub const fn new() -> Keys {
        Keys(Mutex::const_new(None))
    }

    /// The key `kid`, with `fetch` answering the site's `/api/auth/jwks`.
    pub async fn get<F>(&self, kid: &str, fetch: impl FnOnce() -> F) -> Option<Vec<u8>>
    where
        F: Future<Output = Option<Value>>,
    {
        // Held across the fetch, so a burst of calls asks once.
        let mut held = self.0.lock().await;
        if let Some((keys, fetched)) = held.as_ref() {
            if let Some(key) = keys.get(kid) {
                return Some(key.clone());
            }
            if fetched.elapsed() < REFETCH {
                return None;
            }
        }
        let keys = parse(&fetch().await?)?;
        let found = keys.get(kid).cloned();
        *held = Some((keys, Instant::now()));
        found
    }
}

/// The Ed25519 keys in a key set, by id.
pub fn parse(set: &Value) -> Option<HashMap<String, Vec<u8>>> {
    Some(
        set["keys"]
            .as_array()?
            .iter()
            .filter(|k| k["kty"] == "OKP" && k["crv"] == "Ed25519")
            .filter_map(|k| Some((k["kid"].as_str()?.to_string(), b64(k["x"].as_str()?)?)))
            .collect(),
    )
}

/// Signing as the site does, for tests on both sides.
#[doc(hidden)]
pub struct Signer(aws_lc_rs::signature::Ed25519KeyPair);

#[doc(hidden)]
impl Signer {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Signer {
        let rng = aws_lc_rs::rand::SystemRandom::new();
        let pkcs8 = aws_lc_rs::signature::Ed25519KeyPair::generate_pkcs8(&rng).expect("a key");
        Signer(aws_lc_rs::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("its own key"))
    }

    pub fn sign(&self, claims: &Value) -> String {
        let enc = |v: String| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v);
        let input = format!("{}.{}", enc(r#"{"alg":"EdDSA","kid":"k1"}"#.into()), enc(claims.to_string()));
        let signature = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.0.sign(input.as_bytes()));
        format!("{input}.{signature}")
    }

    pub fn key(&self) -> Vec<u8> {
        use aws_lc_rs::signature::KeyPair as _;
        self.0.public_key().as_ref().to_vec()
    }

    pub fn jwks(&self) -> Value {
        let x = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.key());
        serde_json::json!({ "keys": [{ "kty": "OKP", "crv": "Ed25519", "kid": "k1", "x": x }] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn claims(aud: &str, exp: i64) -> Value {
        json!({ "sub": "u1", "aud": aud, "exp": exp })
    }

    #[test]
    fn a_good_token_is_read() {
        let signer = Signer::new();
        let token = signer.sign(&claims("server-1", 1_000));
        assert_eq!(kid(&token).as_deref(), Some("k1"));
        assert_eq!(verify(&token, &signer.key(), "server-1", 900, 5).unwrap()["sub"], "u1");
        assert_eq!(parse(&signer.jwks()).unwrap()["k1"], signer.key());
    }

    #[test]
    fn one_for_another_server_or_past_its_life_is_refused() {
        let signer = Signer::new();
        let token = signer.sign(&claims("server-1", 1_000));
        assert_eq!(verify(&token, &signer.key(), "server-2", 900, 5).unwrap_err(), "audience");
        assert_eq!(verify(&token, &signer.key(), "server-1", 1_006, 5).unwrap_err(), "expired");
        assert_eq!(verify(&signer.sign(&json!({ "aud": "server-1" })), &signer.key(), "server-1", 1, 5).unwrap_err(), "expired");
    }

    #[test]
    fn a_tampered_or_foreign_token_is_refused() {
        let signer = Signer::new();
        let token = signer.sign(&claims("server-1", 1_000));
        assert_eq!(verify(&token, &Signer::new().key(), "server-1", 900, 5).unwrap_err(), "signature");
        let mut parts: Vec<&str> = token.split('.').collect();
        let forged = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims("server-1", 9_999).to_string());
        parts[1] = &forged;
        assert_eq!(verify(&parts.join("."), &signer.key(), "server-1", 900, 5).unwrap_err(), "signature");
    }

    #[tokio::test]
    async fn the_keys_are_asked_for_once() {
        let signer = Signer::new();
        let keys = Keys::new();
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let fetch = || async {
            asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Some(signer.jwks())
        };
        assert!(keys.get("k1", fetch).await.is_some());
        assert!(keys.get("k1", fetch).await.is_some());
        assert!(keys.get("other", fetch).await.is_none(), "too soon to ask again");
        assert_eq!(asked.into_inner(), 1);
    }
}
