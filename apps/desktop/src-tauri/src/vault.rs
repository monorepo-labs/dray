//! The vault's key (#1876): every saved secret is sealed with one random
//! 256-bit key per home, and this is where that key lives. The OS keystore
//! where there is one — Keychain, Credential Manager, Secret Service — and a
//! passphrase on a server, which leaves the vault locked after every restart
//! until someone unlocks it from a card. A Mac dev build keeps the key in a
//! file, since the Keychain ties its grant to a binary every rebuild replaces.
//!
//! `vault.json` beside the sealed files records which keeper holds the key, so
//! a later start never asks a different one, and for a passphrase the key
//! wrapped under it. It holds no secret a disk thief can use without the
//! keeper.

use std::sync::{LazyLock, Mutex};

use anyhow::{bail, Context, Result};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::store;
use crate::vault_tries::{too_many, Limit, Refused};

/// Where the vault's key lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum Keeper {
    Keychain,
    CredentialManager,
    SecretService,
    /// A `0600` file beside the vault: a Mac dev build alone.
    File,
    Passphrase,
}

/// Whether the vault can be read now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum VaultState {
    Open,
    /// A passphrase vault after a restart: nothing saved reads until unlocked.
    Locked,
    /// A passphrase keeper with none set yet: the first save sets one.
    NoPassphrase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub keeper: Keeper,
    pub state: VaultState,
    /// Milliseconds until a passphrase is checked again, after too many wrong
    /// ones. Set on an open vault too, whose Change passphrase waits with the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub retry_after_ms: Option<u64>,
}

/// Emitted with a [`VaultStatus`] whenever it moves, so clients redraw the lock.
pub const VAULT_CHANGED: &str = "vault_changed";

type Key = [u8; 32];

static KEY: Mutex<Option<Key>> = Mutex::new(None);
/// Whether [`KEY`] is set, for whoever waits on the vault opening.
static OPENED: LazyLock<tokio::sync::watch::Sender<bool>> = LazyLock::new(|| tokio::sync::watch::channel(false).0);
static KEEPER: Mutex<Option<Keeper>> = Mutex::new(None);
/// Held across [`unlock`], so setting a key up reads and writes `vault.json` alone.
static SETUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Wrong passphrases, however they were tried.
static LIMIT: LazyLock<Limit> = LazyLock::new(Limit::new);

/// Sealed files open with this, so a file from another format reads as one.
const MAGIC: &[u8] = b"DV1";

/// Argon2id at 64 MiB, three passes: about a third of a second on a small
/// VPS, and what OWASP names for a key that guards more than a login.
const KDF_MEMORY_KIB: u32 = 64 * 1024;
const KDF_PASSES: u32 = 3;

/// A passphrase shorter than this is refused when it is set.
pub const MIN_PASSPHRASE: usize = 8;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VaultFile {
    keeper: Option<Keeper>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    passphrase: Option<Wrapped>,
}

/// The vault key sealed under a key stretched from the passphrase.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wrapped {
    salt: String,
    memory_kib: u32,
    passes: u32,
    key: String,
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

async fn vault_file_path() -> Result<std::path::PathBuf> {
    Ok(secrets_root().await?.join("vault.json"))
}

async fn tries_path() -> Result<std::path::PathBuf> {
    Ok(secrets_root().await?.join("vault-tries.json"))
}

async fn secrets_root() -> Result<std::path::PathBuf> {
    let root = store::app_subdir("secrets").await?;
    store::restrict_to_owner(&root).await;
    Ok(root)
}

/// An error for a file that is there and cannot be read: taken for a vault with
/// no passphrase, the next one set would write a fresh key over the only copy
/// of the one every saved secret is sealed under.
async fn read_vault_file() -> Result<VaultFile> {
    let path = vault_file_path().await?;
    match tokio::fs::read(&path).await {
        Ok(bytes) => serde_json::from_slice(&bytes).context("vault.json is damaged"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(VaultFile::default()),
        Err(e) => Err(e).with_context(|| format!("could not read {}", path.display())),
    }
}

async fn write_vault_file(file: &VaultFile) -> Result<()> {
    crate::secrets::write_private(vault_file_path().await?, serde_json::to_vec_pretty(file)?).await
}

/// The keeper a home with no `vault.json` starts on: the OS keystore in the
/// app's own server, a passphrase in `dray-serve`.
fn default_keeper() -> Keeper {
    if cfg!(not(feature = "keyring")) {
        return Keeper::Passphrase;
    }
    if std::env::var("DRAY_VAULT_KEEPER").is_ok_and(|v| v == "passphrase") {
        return Keeper::Passphrase;
    }
    if cfg!(target_os = "macos") {
        if cfg!(debug_assertions) { Keeper::File } else { Keeper::Keychain }
    } else if cfg!(windows) {
        Keeper::CredentialManager
    } else {
        Keeper::SecretService
    }
}

/// Settles the keeper and, where it is not a passphrase, takes the key from
/// it, making one on first use. A keystore that does not answer on a home
/// that never used it falls back to a passphrase, so a Linux desktop with no
/// keyring still gets a vault.
pub async fn start() -> VaultStatus {
    if let Ok(path) = tries_path().await {
        LIMIT.load(&path).await;
    }
    let read = read_vault_file().await;
    let unread = read.is_err();
    let mut file = read.unwrap_or_else(|e| {
        eprintln!("[vault] {e:#}");
        VaultFile { keeper: Some(default_keeper()), ..Default::default() }
    });
    let recorded = file.keeper;
    let mut keeper = recorded.unwrap_or_else(default_keeper);
    if keeper != Keeper::Passphrase {
        match keystore::load(keeper).await {
            Ok(Some(key)) => set_key(Some(key)),
            Ok(None) if recorded.is_some() && crate::secrets::any_sealed().await => {
                eprintln!("[vault] the key is gone from {keeper:?}; saved secrets cannot be read");
            }
            Ok(None) => {
                let key = fresh_key();
                match keystore::store(keeper, &key).await {
                    Ok(()) => set_key(Some(key)),
                    Err(e) if recorded.is_none() => {
                        eprintln!("[vault] {keeper:?} would not keep the key, so a passphrase does: {e:#}");
                        keeper = Keeper::Passphrase;
                    }
                    Err(e) => eprintln!("[vault] could not keep the key in {keeper:?}: {e:#}"),
                }
            }
            Err(e) if recorded.is_none() => {
                eprintln!("[vault] {keeper:?} did not answer, so a passphrase keeps the key: {e:#}");
                keeper = Keeper::Passphrase;
            }
            Err(e) => eprintln!("[vault] {keeper:?} did not answer: {e:#}"),
        }
    }
    *KEEPER.lock().unwrap() = Some(keeper);
    // Locked, not unset: unlocking reads the file again.
    *PASSPHRASE_SET.lock().unwrap() = file.passphrase.is_some() || unread;
    if recorded != Some(keeper) && (keeper != Keeper::Passphrase || file.passphrase.is_some()) {
        file.keeper = Some(keeper);
        if let Err(e) = write_vault_file(&file).await {
            eprintln!("[vault] could not record the keeper: {e:#}");
        }
    }
    status()
}

/// Whether `vault.json` holds a wrapped key, kept here so `live_state`,
/// which is built synchronously, can say so.
static PASSPHRASE_SET: Mutex<bool> = Mutex::new(false);

fn set_key(key: Option<Key>) {
    let open = key.is_some();
    *KEY.lock().unwrap() = key;
    OPENED.send_replace(open);
}

/// Answers once the vault holds its key, however it came to.
pub async fn opened() {
    let _ = OPENED.subscribe().wait_for(|open| *open).await;
}

/// A keystore read that answered after [`keystore::load`] stopped waiting:
/// the prompt sat on another Space, say. Its key still opens the vault.
fn late(keeper: Keeper, key: Key) {
    if self::keeper() == keeper && !is_open() {
        set_key(Some(key));
    }
}

/// Asks the keystore again for a vault that failed to open, or waits on the
/// prompt still up from the last ask rather than raising a second one.
async fn reopen() -> Result<()> {
    if is_open() {
        return Ok(());
    }
    let keeper = keeper();
    if keystore::asking() {
        let mut open = OPENED.subscribe();
        return match tokio::time::timeout(keystore::WAIT, open.wait_for(|open| *open)).await {
            Ok(Ok(_)) => Ok(()),
            _ => bail!("answer the {} prompt to open the vault", keeper_name(keeper)),
        };
    }
    match keystore::load(keeper).await? {
        Some(key) => set_key(Some(key)),
        None if crate::secrets::any_sealed().await => {
            bail!("the vault's key is gone from the {}; saved secrets cannot be read", keeper_name(keeper))
        }
        None => {
            let key = fresh_key();
            keystore::store(keeper, &key).await?;
            set_key(Some(key));
        }
    }
    Ok(())
}

fn fresh_key() -> Key {
    let mut key = [0u8; 32];
    SystemRandom::new().fill(&mut key).expect("the system's random source");
    key
}

/// What keeps this home's vault key, settled at start.
pub fn keeper() -> Keeper {
    KEEPER.lock().unwrap().unwrap_or_else(default_keeper)
}

/// The vault's state as clients draw it.
pub fn status() -> VaultStatus {
    let keeper = keeper();
    let state = if KEY.lock().unwrap().is_some() {
        VaultState::Open
    } else if keeper == Keeper::Passphrase && !*PASSPHRASE_SET.lock().unwrap() {
        VaultState::NoPassphrase
    } else {
        VaultState::Locked
    };
    let waits = keeper == Keeper::Passphrase && state != VaultState::NoPassphrase;
    let retry_after_ms = LIMIT.left().filter(|_| waits).map(|left| left.as_millis() as u64);
    VaultStatus { keeper, state, retry_after_ms }
}

/// `vault_status` on the serve wire: the lock a server's row draws.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn vault_status() -> Result<VaultStatus, crate::Fail> {
    Ok(status())
}

/// Whether the key is in hand: false is a locked vault, or one with no passphrase yet.
pub fn is_open() -> bool {
    KEY.lock().unwrap().is_some()
}

/// Sets the passphrase on a vault that has none, or unlocks one that does.
/// A wrong one counts towards the wait [`checked`] keeps. A keystore's vault
/// takes no passphrase: unlocking asks the keystore again.
pub async fn unlock(passphrase: &str) -> Result<()> {
    // Two first saves at once would each mint a key, and the later one would
    // orphan whatever the earlier sealed; in turn, the second finds the first's.
    let _setup = SETUP.lock().await;
    if keeper() != Keeper::Passphrase {
        return reopen().await;
    }
    let mut file = read_vault_file().await?;
    let passphrase = passphrase.to_string();
    match file.passphrase.clone() {
        None => {
            if passphrase.chars().count() < MIN_PASSPHRASE {
                bail!("use at least {MIN_PASSPHRASE} characters");
            }
            let key = KEY.lock().unwrap().unwrap_or_else(fresh_key);
            file.keeper = Some(Keeper::Passphrase);
            file.passphrase = Some(wrap_key(&passphrase, &key).await?);
            write_vault_file(&file).await?;
            LIMIT.clear(&tries_path().await?).await;
            *PASSPHRASE_SET.lock().unwrap() = true;
            set_key(Some(key));
        }
        Some(wrapped) => {
            let key = checked(&passphrase, &wrapped).await?;
            set_key(Some(key));
        }
    }
    Ok(())
}

/// Forgets the key until the next unlock. Only a passphrase vault locks: a
/// keystore's would open again on the next read without asking anyone.
pub async fn lock() -> Result<()> {
    let _setup = SETUP.lock().await;
    if keeper() != Keeper::Passphrase {
        bail!("the {} keeps this vault's key, so it cannot be locked", keeper_name(keeper()));
    }
    if !*PASSPHRASE_SET.lock().unwrap() {
        bail!("set a passphrase first");
    }
    set_key(None);
    Ok(())
}

/// Wraps the same key under `new`, once `old` opens it: nothing sealed moves.
pub async fn change_passphrase(old: &str, new: &str) -> Result<()> {
    let _setup = SETUP.lock().await;
    if keeper() != Keeper::Passphrase {
        bail!("the {} keeps this vault's key, so it has no passphrase", keeper_name(keeper()));
    }
    if new.chars().count() < MIN_PASSPHRASE {
        bail!("use at least {MIN_PASSPHRASE} characters");
    }
    let mut file = read_vault_file().await?;
    let Some(wrapped) = file.passphrase.clone() else { bail!("set a passphrase first") };
    let key = checked(old, &wrapped).await?;
    file.passphrase = Some(wrap_key(new, &key).await?);
    write_vault_file(&file).await?;
    set_key(Some(key));
    Ok(())
}

/// Starts the vault over with no key for what it held: a passphrase vault
/// waits for a new passphrase, a keystore's gets a fresh key. The caller
/// deletes the sealed files, which nothing can open any more.
pub async fn reset() -> Result<()> {
    let _setup = SETUP.lock().await;
    let keeper = keeper();
    // Starting over is what a damaged file is left with.
    let mut file = read_vault_file().await.unwrap_or_default();
    if keeper == Keeper::Passphrase {
        file.keeper = Some(Keeper::Passphrase);
        file.passphrase = None;
        write_vault_file(&file).await?;
        LIMIT.clear(&tries_path().await?).await;
        *PASSPHRASE_SET.lock().unwrap() = false;
        set_key(None);
    } else {
        let key = fresh_key();
        keystore::store(keeper, &key).await?;
        set_key(Some(key));
    }
    Ok(())
}

async fn wrap_key(passphrase: &str, key: &Key) -> Result<Wrapped> {
    let passphrase = passphrase.to_string();
    let mut salt = [0u8; 16];
    SystemRandom::new().fill(&mut salt).map_err(|_| anyhow::anyhow!("no random source"))?;
    let kek = tokio::task::spawn_blocking(move || stretch(&passphrase, &salt, KDF_MEMORY_KIB, KDF_PASSES)).await??;
    let sealed = seal_with(&kek, b"dray-vault-key", key)?;
    Ok(Wrapped {
        salt: base64::Engine::encode(&b64(), salt),
        memory_kib: KDF_MEMORY_KIB,
        passes: KDF_PASSES,
        key: base64::Engine::encode(&b64(), sealed),
    })
}

/// [`unwrap_key`], for a passphrase someone typed: every way of trying one
/// comes through here, so the count of wrong ones is one count. A wrong one
/// costs a second on top of the Argon2 pass, and past the limit, a wait during
/// which none is checked.
async fn checked(passphrase: &str, wrapped: &Wrapped) -> Result<Key> {
    match LIMIT.attempt(&tries_path().await?, unwrap_key(passphrase, wrapped)).await {
        Ok(key) => Ok(key),
        Err(Refused::Waiting(left)) => bail!(too_many(left)),
        Err(Refused::Wrong(wait)) => {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            match wait {
                Some(wait) => bail!(too_many(wait)),
                None => bail!("wrong passphrase"),
            }
        }
        Err(Refused::Failed(e)) => Err(e),
    }
}

/// The key `wrapped` seals, none where `passphrase` does not open it.
async fn unwrap_key(passphrase: &str, wrapped: &Wrapped) -> Result<Option<Key>> {
    let passphrase = passphrase.to_string();
    let salt = base64::Engine::decode(&b64(), &wrapped.salt).context("vault.json is damaged")?;
    let sealed = base64::Engine::decode(&b64(), &wrapped.key).context("vault.json is damaged")?;
    let (memory, passes) = (wrapped.memory_kib, wrapped.passes);
    let kek = tokio::task::spawn_blocking(move || stretch(&passphrase, &salt, memory, passes)).await??;
    let Ok(key) = open_with(&kek, b"dray-vault-key", &sealed) else { return Ok(None) };
    key.try_into().map(Some).map_err(|_| anyhow::anyhow!("vault.json is damaged"))
}

fn stretch(passphrase: &str, salt: &[u8], memory_kib: u32, passes: u32) -> Result<Key> {
    let params = argon2::Params::new(memory_kib, passes, 1, Some(32)).map_err(|e| anyhow::anyhow!("{e}"))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = [0u8; 32];
    argon.hash_password_into(passphrase.as_bytes(), salt, &mut out).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(out)
}

/// The keeper as a sentence names it, like "Keychain".
pub fn keeper_name(keeper: Keeper) -> &'static str {
    match keeper {
        Keeper::Keychain => "Keychain",
        Keeper::CredentialManager => "Credential Manager",
        Keeper::SecretService => "keyring",
        Keeper::File => "key file",
        Keeper::Passphrase => "passphrase",
    }
}

/// `value` sealed for the file named `name`. The name is bound in, so a
/// file renamed onto another secret's name fails to open rather than
/// handing over the wrong value.
pub fn seal(name: &str, value: &[u8]) -> Result<Vec<u8>> {
    let key = KEY.lock().unwrap().context("the vault is locked")?;
    let mut out = MAGIC.to_vec();
    out.extend(seal_with(&key, name.as_bytes(), value)?);
    Ok(out)
}

/// What [`seal`] sealed under `name`.
pub fn open(name: &str, sealed: &[u8]) -> Result<Vec<u8>> {
    let key = KEY.lock().unwrap().context("the vault is locked")?;
    let body = sealed.strip_prefix(MAGIC).context("not a sealed secret")?;
    open_with(&key, name.as_bytes(), body).map_err(|_| anyhow::anyhow!("{name} does not open with this vault's key"))
}

fn seal_with(key: &Key, aad: &[u8], value: &[u8]) -> Result<Vec<u8>> {
    let sealing = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).map_err(|_| anyhow::anyhow!("bad key"))?);
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).map_err(|_| anyhow::anyhow!("no random source"))?;
    let mut body = value.to_vec();
    sealing
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut body)
        .map_err(|_| anyhow::anyhow!("could not seal"))?;
    let mut out = nonce.to_vec();
    out.extend(body);
    Ok(out)
}

fn open_with(key: &Key, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, ()> {
    if sealed.len() < NONCE_LEN {
        return Err(());
    }
    let opening = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).map_err(drop)?);
    let (nonce, body) = sealed.split_at(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(drop)?;
    let mut body = body.to_vec();
    let plain = opening.open_in_place(nonce, Aad::from(aad), &mut body).map_err(drop)?;
    Ok(plain.to_vec())
}

/// A saved secret crossing from the machine that keeps it to the one whose
/// card asked: sealed to a key only the asking machine holds, so the app
/// carrying it between them never sees the value. X25519, HKDF-SHA256 and
/// ChaCha20-Poly1305, with the name and the asker's key bound in.
pub mod transfer {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result};
    use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, X25519};
    use ring::hkdf::{Salt, HKDF_SHA256};
    use ring::rand::SystemRandom;
    use serde::{Deserialize, Serialize};

    /// The asker's half for each open card it minted one for. Memory alone:
    /// a restart makes a fresh one on the next tap.
    static KEYS: Mutex<Option<HashMap<String, (EphemeralPrivateKey, Vec<u8>, Instant)>>> = Mutex::new(None);

    /// How long a minted key waits for its value.
    const WAIT: Duration = Duration::from_secs(10 * 60);

    /// What the keeping machine sends: its one-use public key and the value sealed.
    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Sealed {
        pub ephemeral: String,
        pub sealed: String,
    }

    fn b64() -> base64::engine::GeneralPurpose {
        base64::engine::general_purpose::STANDARD
    }

    /// The asking machine: a fresh key for `request_id`'s card, its public
    /// half as base64 for the app to hand the keeping machine.
    pub fn mint(request_id: &str) -> Result<String> {
        let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).map_err(|_| anyhow::anyhow!("no random source"))?;
        let public = private.compute_public_key().map_err(|_| anyhow::anyhow!("no public key"))?.as_ref().to_vec();
        let text = base64::Engine::encode(&b64(), &public);
        let mut keys = KEYS.lock().unwrap();
        let keys = keys.get_or_insert_with(HashMap::new);
        keys.retain(|_, (_, _, at)| at.elapsed() < WAIT);
        keys.insert(request_id.to_string(), (private, public, Instant::now()));
        Ok(text)
    }

    fn key_from(shared: &[u8], name: &str, asker: &[u8]) -> Result<[u8; 32], ring::error::Unspecified> {
        let mut info = b"dray-secret-transfer:".to_vec();
        info.extend(name.as_bytes());
        let info = [info.as_slice(), asker];
        let mut key = [0u8; 32];
        Salt::new(HKDF_SHA256, b"dray-vault-v1").extract(shared).expand(&info, HKDF_SHA256)?.fill(&mut key)?;
        Ok(key)
    }

    /// The keeping machine: `value` sealed to the asker's `public_key`.
    pub fn seal(public_key: &str, name: &str, value: &[u8]) -> Result<Sealed> {
        let asker = base64::Engine::decode(&b64(), public_key).context("not a key")?;
        let mine = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).map_err(|_| anyhow::anyhow!("no random source"))?;
        let ephemeral = mine.compute_public_key().map_err(|_| anyhow::anyhow!("no public key"))?.as_ref().to_vec();
        let key = agree_ephemeral(mine, &UnparsedPublicKey::new(&X25519, &asker), |shared| key_from(shared, name, &asker))
            .map_err(|_| anyhow::anyhow!("not a key"))?
            .map_err(|_| anyhow::anyhow!("could not derive a key"))?;
        let sealed = super::seal_with(&key, name.as_bytes(), value)?;
        Ok(Sealed { ephemeral: base64::Engine::encode(&b64(), ephemeral), sealed: base64::Engine::encode(&b64(), sealed) })
    }

    /// The asking machine: what `seal` sealed for `request_id`'s card. The
    /// key is used once and dropped, whether or not the value opens.
    pub fn open(request_id: &str, name: &str, sealed: &Sealed) -> Result<Vec<u8>> {
        let (private, asker, _) = KEYS
            .lock()
            .unwrap()
            .as_mut()
            .and_then(|keys| keys.remove(request_id))
            .context("this card's key is gone, as after a restart: use it again")?;
        let theirs = base64::Engine::decode(&b64(), &sealed.ephemeral).context("not a key")?;
        let body = base64::Engine::decode(&b64(), &sealed.sealed).context("not a sealed value")?;
        let key = agree_ephemeral(private, &UnparsedPublicKey::new(&X25519, &theirs), |shared| key_from(shared, name, &asker))
            .map_err(|_| anyhow::anyhow!("not a key"))?
            .map_err(|_| anyhow::anyhow!("could not derive a key"))?;
        super::open_with(&key, name.as_bytes(), &body).map_err(|_| anyhow::anyhow!("{name} did not open: sealed for another card or name"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_the_card_that_minted_the_key_opens_the_value() {
            let public = mint("r1").unwrap();
            let sealed = seal(&public, "GH_TOKEN", b"ghp_value").unwrap();
            assert!(!sealed.sealed.contains("ghp_value"));
            assert!(open("r1", "NPM_TOKEN", &sealed).is_err(), "another name");
            let again = mint("r1").unwrap();
            let sealed = seal(&again, "GH_TOKEN", b"ghp_value").unwrap();
            assert_eq!(open("r1", "GH_TOKEN", &sealed).unwrap(), b"ghp_value");
            assert!(open("r1", "GH_TOKEN", &sealed).is_err(), "a key opens once");
        }
    }
}

/// The OS keystores, one item each holding the key as base64, named for the
/// home so a second home on the machine keeps its own.
mod keystore {
    use super::{Keeper, Key};
    use anyhow::{bail, Context, Result};
    use std::sync::atomic::{AtomicBool, Ordering};

    #[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "keyring")))]
    const SERVICE: &str = "Dray vault";

    async fn account() -> Result<String> {
        Ok(crate::store::get_home_app_dir().await?.display().to_string())
    }

    fn decode(text: &[u8]) -> Result<Key> {
        let bytes = base64::Engine::decode(&super::b64(), text).context("the stored key is damaged")?;
        bytes.try_into().map_err(|_| anyhow::anyhow!("the stored key is damaged"))
    }

    fn encode(key: &Key) -> String {
        base64::Engine::encode(&super::b64(), key)
    }

    /// The key `keeper` holds for this home, none where it holds none yet.
    pub async fn load(keeper: Keeper) -> Result<Option<Key>> {
        let account = account().await?;
        match keeper {
            Keeper::File => {
                let path = super::secrets_root().await?.join("vault.key");
                match tokio::fs::read(&path).await {
                    Ok(text) => decode(text.trim_ascii()).map(Some),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(e.into()),
                }
            }
            Keeper::Passphrase => Ok(None),
            other => {
                if ASKING.swap(true, Ordering::SeqCst) {
                    bail!("the {} is still asking", super::keeper_name(other));
                }
                let (answer, answered) = tokio::sync::oneshot::channel();
                // Run to the end whoever still waits, so a prompt answered
                // past the timeout opens the vault instead of going nowhere.
                tokio::spawn(async move {
                    let read = match tokio::task::spawn_blocking(move || read(other, &account)).await {
                        Ok(read) => read.and_then(|text| text.map(|t| decode(t.as_bytes())).transpose()),
                        Err(e) => Err(e.into()),
                    };
                    ASKING.store(false, Ordering::SeqCst);
                    if let Err(Ok(Some(key))) = answer.send(read) {
                        super::late(other, key);
                    }
                });
                tokio::time::timeout(WAIT, answered)
                    .await
                    .context("the keystore did not answer")?
                    .context("the keystore read stopped")?
            }
        }
    }

    fn read(keeper: Keeper, account: &str) -> Result<Option<String>> {
        #[cfg(test)]
        if let Some((answered, key)) = FAKE.lock().unwrap().take() {
            let _ = answered.recv();
            return Ok(Some(encode(&key)));
        }
        native::read(keeper, account)
    }

    #[cfg(test)]
    static FAKE: std::sync::Mutex<Option<(std::sync::mpsc::Receiver<()>, Key)>> = std::sync::Mutex::new(None);

    /// A keystore whose next read answers `key` once told to, as a prompt does.
    #[cfg(test)]
    pub(super) fn fake(key: Key) -> std::sync::mpsc::Sender<()> {
        let (answer, answered) = std::sync::mpsc::channel();
        *FAKE.lock().unwrap() = Some((answered, key));
        answer
    }

    /// Whether a keystore read is out, its prompt maybe still on screen.
    pub fn asking() -> bool {
        ASKING.load(Ordering::SeqCst)
    }

    /// Hands `key` to `keeper` for this home.
    pub async fn store(keeper: Keeper, key: &Key) -> Result<()> {
        let account = account().await?;
        let text = encode(key);
        match keeper {
            Keeper::File => {
                let path = super::secrets_root().await?.join("vault.key");
                crate::secrets::write_private(path, text.into_bytes()).await
            }
            Keeper::Passphrase => bail!("a passphrase keeps no stored key"),
            other => patient(tokio::task::spawn_blocking(move || native::write(other, &account, &text))).await,
        }
    }

    /// A keyring may raise an unlock prompt nobody answers, so a keystore
    /// gets 20 seconds before the vault carries on without it.
    pub(super) const WAIT: std::time::Duration =
        std::time::Duration::from_millis(if cfg!(test) { 2_000 } else { 20_000 });

    /// One read at a time: a second would stack a second prompt on the first.
    static ASKING: AtomicBool = AtomicBool::new(false);

    async fn patient<T>(work: tokio::task::JoinHandle<Result<T>>) -> Result<T> {
        tokio::time::timeout(WAIT, work).await.context("the keystore did not answer")??
    }

    #[cfg(target_os = "macos")]
    mod native {
        use super::super::Keeper;
        use anyhow::{bail, Result};
        use security_framework::passwords::{get_generic_password, set_generic_password};

        /// errSecItemNotFound.
        const NOT_FOUND: i32 = -25300;

        /// The key's text in this OS's keystore, none where it has no item.
        pub fn read(keeper: Keeper, account: &str) -> Result<Option<String>> {
            if keeper != Keeper::Keychain {
                bail!("{keeper:?} is not on a Mac");
            }
            match get_generic_password(super::SERVICE, account) {
                Ok(bytes) => Ok(Some(String::from_utf8(bytes)?)),
                Err(e) if e.code() == NOT_FOUND => Ok(None),
                Err(e) => bail!("Keychain: {e}"),
            }
        }

        /// Stores the key's text in this OS's keystore, replacing any.
        pub fn write(keeper: Keeper, account: &str, text: &str) -> Result<()> {
            if keeper != Keeper::Keychain {
                bail!("{keeper:?} is not on a Mac");
            }
            set_generic_password(super::SERVICE, account, text.as_bytes()).map_err(|e| anyhow::anyhow!("Keychain: {e}"))
        }
    }

    #[cfg(windows)]
    mod native {
        use super::super::Keeper;
        use anyhow::{bail, Result};
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
        use windows_sys::Win32::Security::Credentials::{
            CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
        };

        fn target(account: &str) -> Vec<u16> {
            format!("{}:{account}", super::SERVICE).encode_utf16().chain(Some(0)).collect()
        }

        /// The key's text in this OS's keystore, none where it has no item.
        pub fn read(keeper: Keeper, account: &str) -> Result<Option<String>> {
            if keeper != Keeper::CredentialManager {
                bail!("{keeper:?} is not on Windows");
            }
            let target = target(account);
            let mut found: *mut CREDENTIALW = std::ptr::null_mut();
            // SAFETY: `target` is NUL-terminated, and `found` is freed below with CredFree.
            let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) };
            if ok == 0 {
                let error = unsafe { GetLastError() };
                if error == ERROR_NOT_FOUND {
                    return Ok(None);
                }
                bail!("Credential Manager: error {error}");
            }
            // SAFETY: CredReadW succeeded, so `found` points at a credential whose
            // blob is `CredentialBlobSize` bytes long.
            let text = unsafe {
                let cred = &*found;
                let blob = std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize).to_vec();
                CredFree(found as *const _);
                blob
            };
            Ok(Some(String::from_utf8(text)?))
        }

        /// Stores the key's text in this OS's keystore, replacing any.
        pub fn write(keeper: Keeper, account: &str, text: &str) -> Result<()> {
            if keeper != Keeper::CredentialManager {
                bail!("{keeper:?} is not on Windows");
            }
            let mut target = target(account);
            let mut blob = text.as_bytes().to_vec();
            // SAFETY: a zeroed CREDENTIALW is valid; every pointer set below
            // outlives the call.
            let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
            cred.Type = CRED_TYPE_GENERIC;
            cred.TargetName = target.as_mut_ptr();
            cred.CredentialBlobSize = blob.len() as u32;
            cred.CredentialBlob = blob.as_mut_ptr();
            cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
            if unsafe { CredWriteW(&cred, 0) } == 0 {
                bail!("Credential Manager: error {}", unsafe { GetLastError() });
            }
            Ok(())
        }
    }

    #[cfg(all(target_os = "linux", feature = "keyring"))]
    mod native {
        use std::collections::HashMap;

        use super::super::Keeper;
        use anyhow::{bail, Result};
        use secret_service::{EncryptionType, SecretService};

        fn attributes(account: &str) -> HashMap<&str, &str> {
            HashMap::from([("application", "dray"), ("vault", account)])
        }

        /// Runs on a blocking thread inside the server's runtime; zbus, on its
        /// own executor, is happy to be awaited from there.
        fn block<T>(work: impl std::future::Future<Output = Result<T>>) -> Result<T> {
            tokio::runtime::Handle::current().block_on(work)
        }

        /// The key's text in this OS's keystore, none where it has no item.
        pub fn read(keeper: Keeper, account: &str) -> Result<Option<String>> {
            if keeper != Keeper::SecretService {
                bail!("{keeper:?} is not on Linux");
            }
            block(async {
                let service = SecretService::connect(EncryptionType::Plain).await?;
                let found = service.search_items(attributes(account)).await?;
                let Some(item) = found.unlocked.first().or(found.locked.first()) else { return Ok(None) };
                item.ensure_unlocked().await?;
                Ok(Some(String::from_utf8(item.get_secret().await?)?))
            })
        }

        /// Stores the key's text in this OS's keystore, replacing any.
        pub fn write(keeper: Keeper, account: &str, text: &str) -> Result<()> {
            if keeper != Keeper::SecretService {
                bail!("{keeper:?} is not on Linux");
            }
            block(async {
                let service = SecretService::connect(EncryptionType::Plain).await?;
                let collection = service.get_default_collection().await?;
                collection.ensure_unlocked().await?;
                collection.create_item(super::SERVICE, attributes(account), text.as_bytes(), true, "text/plain").await?;
                Ok(())
            })
        }
    }

    /// `dray-serve` on Linux, and any other target: no keystore, so the
    /// passphrase keeper is the only one ever picked.
    #[cfg(not(any(target_os = "macos", windows, all(target_os = "linux", feature = "keyring"))))]
    mod native {
        use super::super::Keeper;
        use anyhow::{bail, Result};

        /// No OS keystore in this build.
        pub fn read(keeper: Keeper, _account: &str) -> Result<Option<String>> {
            bail!("{keeper:?} is not built into this server")
        }

        /// No OS keystore in this build.
        pub fn write(keeper: Keeper, _account: &str, _text: &str) -> Result<()> {
            bail!("{keeper:?} is not built into this server")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Keychain prompt left unanswered past the wait (on another Space,
    /// say) must not leave the vault locked until a restart: Unlock waits on
    /// that same prompt rather than raising a second, and its answer opens it.
    #[tokio::test]
    async fn a_keychain_prompt_answered_late_still_opens_the_vault() {
        let key = fresh_key();
        *KEEPER.lock().unwrap() = Some(Keeper::Keychain);
        let answer = keystore::fake(key);
        assert!(keystore::load(Keeper::Keychain).await.is_err(), "nobody answered in time");
        assert!(keystore::asking() && !is_open(), "the prompt is still up");
        let (unlocked, _) = tokio::join!(unlock(""), async { answer.send(()) });
        unlocked.expect("Unlock waits on the open prompt");
        assert!(is_open() && *KEY.lock().unwrap() == Some(key));
        assert!(!keystore::asking());
    }

    #[test]
    fn a_sealed_value_opens_only_under_its_own_name() {
        let key = [3u8; 32];
        let sealed = seal_with(&key, b"GH_TOKEN", b"ghp_value").unwrap();
        assert_eq!(open_with(&key, b"GH_TOKEN", &sealed).unwrap(), b"ghp_value");
        assert!(open_with(&key, b"NPM_TOKEN", &sealed).is_err(), "a file moved onto another name");
        assert!(open_with(&[4u8; 32], b"GH_TOKEN", &sealed).is_err(), "another vault's key");
        assert!(!sealed.windows(9).any(|w| w == b"ghp_value"), "nothing readable on disk");
    }

    #[test]
    fn a_passphrase_stretches_the_same_way_twice() {
        let salt = [1u8; 16];
        let a = stretch("correct horse", &salt, 1024, 1).unwrap();
        assert_eq!(a, stretch("correct horse", &salt, 1024, 1).unwrap());
        assert_ne!(a, stretch("correct horsf", &salt, 1024, 1).unwrap());
    }
}
