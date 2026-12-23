//! Certificates from public CAs over ACME, in the order given.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::OnceCell;

use crate::log;

/// One CA's whole order, before the next CA is tried. ZeroSSL can leave a
/// challenge `processing` for good.
const ORDER_TIMEOUT: Duration = Duration::from_secs(150);

/// HTTP-01 answers while an order waits on them, token to key authorization,
/// read by the port-80 listener.
#[derive(Clone, Default)]
pub struct Challenges(Arc<Mutex<HashMap<String, String>>>);

impl Challenges {
    pub(crate) fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The key authorization for an HTTP-01 `token`, while its order waits on it.
    pub fn answer(&self, token: &str) -> Option<String> {
        self.map().get(token).cloned()
    }
}

/// One ACME CA to ask, in the order given.
pub struct CaSettings {
    /// `zerossl`, `letsencrypt`: names the account's file and the logs.
    pub name: String,
    pub directory: String,
    /// ZeroSSL's external account binding: key id, and the HMAC key as
    /// base64url, as ZeroSSL hands it out.
    pub eab: Option<(String, String)>,
    /// A PEM root the CA's own TLS is checked against, for a test CA.
    pub root_cert: Option<String>,
}

/// The CAs a service asks: ZeroSSL where the environment holds its EAB keys,
/// then Let's Encrypt unless told not to. `ACME_*_DIRECTORY` and
/// `ACME_ROOT_CERT` point both at a test CA.
pub fn cas(letsencrypt: bool) -> Vec<CaSettings> {
    let env = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let root_cert = env("ACME_ROOT_CERT");
    let mut cas = Vec::new();
    if let (Some(kid), Some(hmac)) = (env("ZEROSSL_EAB_KID"), env("ZEROSSL_EAB_HMAC_KEY")) {
        cas.push(CaSettings {
            name: "zerossl".into(),
            directory: env("ACME_ZEROSSL_DIRECTORY").unwrap_or_else(|| instant_acme::ZeroSsl::Production.url().into()),
            eab: Some((kid, hmac)),
            root_cert: root_cert.clone(),
        });
    }
    if letsencrypt {
        cas.push(CaSettings {
            name: "letsencrypt".into(),
            directory: env("ACME_LETSENCRYPT_DIRECTORY").unwrap_or_else(|| instant_acme::LetsEncrypt::Production.url().into()),
            eab: None,
            root_cert,
        });
    }
    cas
}

struct Ca {
    settings: CaSettings,
    account: OnceCell<instant_acme::Account>,
}

pub struct Acme {
    cas: Vec<Ca>,
    state: PathBuf,
    email: Option<String>,
    challenges: Challenges,
}

impl Acme {
    /// Asks nothing yet. Each CA's account is opened on its first order and
    /// kept in `state` as `acme-<name>.json` (owner only), so a CA that is
    /// down when the service starts is only down for that order.
    pub fn new(cas: Vec<CaSettings>, state: &Path, email: Option<String>, challenges: Challenges) -> Self {
        let cas = cas.into_iter().map(|settings| Ca { settings, account: OnceCell::new() }).collect();
        Self { cas, state: state.into(), email, challenges }
    }

    /// Has `csr_der` signed for `name`, by the first CA that will.
    pub async fn issue(&self, name: &str, csr_der: &[u8]) -> Result<String, String> {
        let mut last = "no ACME CA to ask".to_string();
        for ca in &self.cas {
            let by = &ca.settings.name;
            let order = async {
                let account = ca.account(&self.state, self.email.as_deref()).await?;
                issue(account, name, csr_der, &self.challenges).await
            };
            match tokio::time::timeout(ORDER_TIMEOUT, order).await {
                Ok(Ok(chain)) => {
                    log!("acme.issued", ca = by, name = name);
                    return Ok(chain);
                }
                Ok(Err(e)) => last = format!("{by}: {e}"),
                Err(_) => last = format!("{by}: no certificate in {}s", ORDER_TIMEOUT.as_secs()),
            }
            log!("acme.failed", ca = by, name = name, reason = last);
        }
        Err(last)
    }
}

impl Ca {
    async fn account(&self, state: &Path, email: Option<&str>) -> Result<&instant_acme::Account, String> {
        let open = || async {
            let account = open_account(&self.settings, state, email).await.map_err(|e| format!("account: {e}"))?;
            log!("issuer.acme", ca = self.settings.name, account = account.id());
            Ok(account)
        };
        self.account.get_or_try_init(open).await
    }
}

async fn open_account(ca: &CaSettings, state: &Path, email: Option<&str>) -> Result<instant_acme::Account, String> {
    use instant_acme::{Account, ExternalAccountKey, NewAccount};
    let builder = || match &ca.root_cert {
        Some(pem) => Account::builder_with_root(pem).map_err(|e| e.to_string()),
        None => Account::builder().map_err(|e| e.to_string()),
    };
    let file = state.join(format!("acme-{}.json", ca.name));
    if let Ok(json) = std::fs::read_to_string(&file) {
        let creds = serde_json::from_str(&json).map_err(|e| format!("{}: {e}", file.display()))?;
        return builder()?.from_credentials(creds).await.map_err(|e| e.to_string());
    }
    let eab = match &ca.eab {
        Some((kid, hmac)) => {
            let key = data_encoding::BASE64URL_NOPAD
                .decode(hmac.trim_end_matches('=').as_bytes())
                .map_err(|_| "the EAB HMAC key is not base64url".to_string())?;
            Some(ExternalAccountKey::new(kid.clone(), &key))
        }
        None => None,
    };
    let contact = email.map(|e| format!("mailto:{e}"));
    let contacts: Vec<&str> = contact.iter().map(String::as_str).collect();
    let new = NewAccount { contact: &contacts, terms_of_service_agreed: true, only_return_existing: false };
    let (account, creds) = builder()?.create(&new, ca.directory.clone(), eab.as_ref()).await.map_err(|e| e.to_string())?;
    let json = serde_json::to_string(&creds).map_err(|e| e.to_string())?;
    write_private(&file, json.as_bytes())?;
    Ok(account)
}

async fn issue(account: &instant_acme::Account, name: &str, csr_der: &[u8], challenges: &Challenges) -> Result<String, String> {
    use instant_acme::{AuthorizationStatus, ChallengeType, Identifier, NewOrder, OrderStatus, RetryPolicy};
    let ids = [Identifier::Dns(name.to_string())];
    let mut order = account.new_order(&NewOrder::new(&ids)).await.map_err(|e| format!("order: {e}"))?;
    let mut tokens = Vec::new();
    let result = async {
        let mut authzs = order.authorizations();
        while let Some(authz) = authzs.next().await {
            let mut authz = authz.map_err(|e| format!("authorization: {e}"))?;
            match authz.status {
                AuthorizationStatus::Valid => continue,
                AuthorizationStatus::Pending => {}
                other => return Err(format!("authorization {other:?}")),
            }
            let mut challenge = authz.challenge(ChallengeType::Http01).ok_or("no http-01 challenge offered")?;
            let answer = challenge.key_authorization().as_str().to_string();
            challenges.map().insert(challenge.token.clone(), answer);
            tokens.push(challenge.token.clone());
            challenge.set_ready().await.map_err(|e| format!("challenge: {e}"))?;
        }
        let retry = RetryPolicy::new().timeout(Duration::from_secs(120));
        match order.poll_ready(&retry).await.map_err(|e| format!("order: {e}"))? {
            OrderStatus::Ready => {}
            status => return Err(format!("order ended {status:?}")),
        }
        order.finalize_csr(csr_der).await.map_err(|e| format!("finalize: {e}"))?;
        order.poll_certificate(&retry).await.map_err(|e| format!("certificate: {e}"))
    }
    .await;
    for token in &tokens {
        challenges.map().remove(token);
    }
    if result.is_err() {
        // A pending authorization comes back to the next order for the
        // name, stuck as it was; dropping it gives that order a fresh one.
        let mut authzs = order.authorizations();
        while let Some(Ok(mut authz)) = authzs.next().await {
            if authz.status == AuthorizationStatus::Pending {
                let _ = authz.deactivate().await;
            }
        }
    }
    result
}

/// Writes `bytes` to `path` readable by this user alone.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}
