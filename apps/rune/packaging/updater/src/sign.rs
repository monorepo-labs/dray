//! Whether a file is a release of ours: the minisign signature the feed carries
//! for it, checked against the key every installed Dray holds.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};
use semver::Version;

/// The public half, from the config the bundler signs under.
pub fn key() -> String {
    let conf = include_str!("../../bundle/tauri.conf.json");
    let conf: serde_json::Value = serde_json::from_str(conf).unwrap_or_default();
    conf["plugins"]["updater"]["pubkey"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Whether `bytes` were signed by `key` as this very `version`. The feed itself
/// is not signed, so without the second half anyone who could change it could
/// offer an old release, holes and all, as a new one.
pub fn check(bytes: &[u8], signature: &str, key: &str, version: &Version) -> Result<(), String> {
    let key = PublicKey::decode(&text(key)?).map_err(|e| format!("the update key: {e}"))?;
    let signature = Signature::decode(&text(signature)?).map_err(|e| format!("the signature: {e}"))?;
    key.verify(bytes, &signature, false)
        .map_err(|e| format!("not a release of ours: {e}"))?;
    named(&signature, version)
}

/// Whether `signature` says it is for `version`, before its file is fetched.
/// Nothing is trusted by this: it only spares a download [`check`] would refuse.
pub fn names(signature: &str, version: &Version) -> Result<(), String> {
    let signature = Signature::decode(&text(signature)?).map_err(|e| format!("the signature: {e}"))?;
    named(&signature, version)
}

fn named(signature: &Signature, version: &Version) -> Result<(), String> {
    let signed = signature.trusted_comment().split('\t').find_map(|field| {
        let version = field.strip_prefix("version:")?;
        Version::parse(version.trim_start_matches('v')).ok()
    });
    match signed {
        Some(signed) if signed == *version => Ok(()),
        Some(signed) => Err(format!("offered as {version}, signed as {signed}")),
        None => Err("its signature names no version".into()),
    }
}

/// Both the key and a signature travel as base64 of minisign's own text.
fn text(encoded: &str) -> Result<String, String> {
    let bytes = STANDARD.decode(encoded.trim()).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}
