//! The service's own certificate, for its own name. Kept in the state
//! directory beside its key, so a restart serves at once, and renewed once a
//! third of its life is left. Before the name's DNS points here no CA can
//! reach port 80, so the first issue retries until it can.

use std::future::Future;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use rcgen::{CertificateParams, CertificateSigningRequest, KeyPair};
use tokio_rustls::TlsAcceptor;

use crate::{log, write_private};

const CHECK: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_MIN: Duration = Duration::from_secs(30);
const RETRY_MAX: Duration = Duration::from_secs(10 * 60);

/// The TLS a listener serves with, empty until there is a certificate and
/// swapped when it is renewed.
pub type Slot = Arc<RwLock<Option<TlsAcceptor>>>;

/// Loads what is on disk, `<file>-key.pem` and `<file>-cert.pem` in `state`,
/// then keeps the certificate for `name` issued and fresh for the life of the
/// process. `issue` has a CSR signed and answers the chain.
pub async fn keep<F>(name: &str, state: &Path, file: &str, slot: &Slot, issue: impl Fn(CertificateSigningRequest) -> F)
where
    F: Future<Output = Result<String, String>>,
{
    let (key_path, cert_path) = (state.join(format!("{file}-key.pem")), state.join(format!("{file}-cert.pem")));
    let key = match load_key(&key_path) {
        Ok(key) => key,
        Err(e) => return log!("own.fatal", reason = e),
    };
    if let Ok(chain) = std::fs::read_to_string(&cert_path) {
        if freshness(&chain, name).is_some() {
            install(slot, name, &chain, &key);
        }
    }
    let mut wait = RETRY_MIN;
    // A certificate the disk refused, served all the same. Judged off the disk
    // alone it read as missing, and the next was ordered at once, without end.
    let mut unsaved: Option<String> = None;
    loop {
        if let Some(chain) = &unsaved {
            if write_private(&cert_path, chain.as_bytes()).is_ok() {
                unsaved = None;
            }
        }
        let held = unsaved.clone().or_else(|| std::fs::read_to_string(&cert_path).ok());
        let fresh = held.as_deref().and_then(|c| freshness(c, name)).unwrap_or(false);
        if fresh {
            wait = RETRY_MIN;
            tokio::time::sleep(CHECK).await;
            continue;
        }
        let csr = csr_for(name, &key);
        let issued = match csr {
            Ok(csr) => issue(csr).await,
            Err(e) => Err(format!("CSR: {e}")),
        };
        match issued {
            Ok(chain) => {
                install(slot, name, &chain, &key);
                if let Err(e) = write_private(&cert_path, chain.as_bytes()) {
                    log!("own.save_failed", reason = e);
                    unsaved = Some(chain);
                }
                wait = RETRY_MIN;
            }
            Err(_) => {
                // Logged where it failed. Waiting for DNS lands here too.
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(RETRY_MAX);
            }
        }
    }
}

/// A CSR naming `name` alone, as subject alt name and common name: a CA
/// refuses one whose subject says anything else (rcgen's default subject is
/// "rcgen self signed cert").
fn csr_for(name: &str, key: &KeyPair) -> Result<CertificateSigningRequest, rcgen::Error> {
    let mut params = CertificateParams::new(vec![name.to_string()])?;
    params.distinguished_name = rcgen::DistinguishedName::new();
    params.distinguished_name.push(rcgen::DnType::CommonName, name);
    params.serialize_request(key)
}

fn load_key(path: &Path) -> Result<KeyPair, String> {
    if let Ok(pem) = std::fs::read_to_string(path) {
        return KeyPair::from_pem(&pem).map_err(|e| format!("{}: {e}", path.display()));
    }
    let key = KeyPair::generate().map_err(|e| e.to_string())?;
    write_private(path, key.serialize_pem().as_bytes())?;
    Ok(key)
}

fn install(slot: &Slot, name: &str, chain: &str, key: &KeyPair) {
    match acceptor(chain, &key.serialize_pem()) {
        Ok(acceptor) => {
            *slot.write().unwrap_or_else(|e| e.into_inner()) = Some(acceptor);
            log!("own.installed", name = name, expires = expiry(chain).unwrap_or_default());
        }
        Err(e) => log!("own.install_failed", reason = e),
    }
}

fn acceptor(chain: &str, key: &str) -> Result<TlsAcceptor, String> {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    let certs = CertificateDer::pem_slice_iter(chain.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let key = PrivateKeyDer::from_pem_slice(key.as_bytes()).map_err(|e| e.to_string())?;
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| e.to_string())?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// `None` where the leaf does not name `name` or has expired, else whether a
/// third of its life is left.
fn freshness(chain: &str, name: &str) -> Option<bool> {
    let (_, pem) = x509_parser::pem::parse_x509_pem(chain.as_bytes()).ok()?;
    let cert = pem.parse_x509().ok()?;
    let names = cert.subject_alternative_name().ok()??;
    let named = names.value.general_names.iter().any(|n| matches!(n, x509_parser::extensions::GeneralName::DNSName(d) if *d == name));
    let (from, to) = (cert.validity().not_before.timestamp(), cert.validity().not_after.timestamp());
    let now = chrono::Utc::now().timestamp();
    (named && now < to).then_some((to - now) * 3 > (to - from))
}

fn expiry(chain: &str) -> Option<String> {
    let (_, pem) = x509_parser::pem::parse_x509_pem(chain.as_bytes()).ok()?;
    Some(pem.parse_x509().ok()?.validity().not_after.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use chrono::Datelike;

    use super::*;

    #[tokio::test]
    async fn it_negotiates_the_hybrid_post_quantum_group() {
        let key = KeyPair::generate().unwrap();
        let cert = CertificateParams::new(vec!["own.localhost".to_string()]).unwrap().self_signed(&key).unwrap();
        let server = acceptor(&cert.pem(), &key.serialize_pem()).unwrap();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(cert.der().clone()).unwrap();
        let client = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let client = tokio_rustls::TlsConnector::from(Arc::new(client));
        let (a, b) = tokio::io::duplex(1 << 16);
        let name = rustls::pki_types::ServerName::try_from("own.localhost").unwrap();
        let (served, _) = tokio::join!(server.accept(a), client.connect(name, b));
        let group = served.unwrap().get_ref().1.negotiated_key_exchange_group().map(|g| g.name());
        assert_eq!(group, Some(rustls::NamedGroup::X25519MLKEM768));
    }
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("dray-certs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Signs whatever it is asked, for `days`, and counts the orders.
    struct Ca(KeyPair, i64, AtomicU32);

    impl Ca {
        fn new(days: i64) -> Ca {
            Ca(KeyPair::generate().unwrap(), days, AtomicU32::new(0))
        }

        /// A chain for `name` and `key`, begun 30 days ago.
        fn cert(&self, name: &str, key: &KeyPair) -> String {
            let mut params = CertificateParams::new(vec![name.to_string()]).unwrap();
            let now = chrono::Utc::now();
            let day = |d: i64| {
                let at = (now + chrono::Duration::days(d)).date_naive();
                rcgen::date_time_ymd(at.year(), at.month() as u8, at.day() as u8)
            };
            (params.not_before, params.not_after) = (day(-30), day(self.1));
            let ca = CertificateParams::default();
            let issuer = rcgen::Issuer::from_params(&ca, &self.0);
            params.signed_by(key, &issuer).unwrap().pem()
        }
    }

    /// Runs `keep` until it has nothing left to do for an hour.
    async fn run(dir: &Path, ca: &Ca) -> Slot {
        let slot = Slot::default();
        let issue = |_| {
            ca.2.fetch_add(1, Ordering::Relaxed);
            let key = KeyPair::from_pem(&std::fs::read_to_string(dir.join("own-key.pem")).unwrap()).unwrap();
            std::future::ready(Ok(ca.cert("own.localhost", &key)))
        };
        let _ = tokio::time::timeout(Duration::from_secs(3600), keep("own.localhost", dir, "own", &slot, issue)).await;
        slot
    }

    #[tokio::test(start_paused = true)]
    async fn a_restart_serves_what_is_on_disk_without_asking() {
        let (dir, ca) = (scratch("restart"), Ca::new(60));
        assert!(run(&dir, &ca).await.read().unwrap().is_some());
        assert!(run(&dir, &ca).await.read().unwrap().is_some());
        assert_eq!(ca.2.load(Ordering::Relaxed), 1);
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("own-key.pem")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "the key is this user's alone");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn one_nearing_its_end_is_served_and_replaced() {
        let (dir, old, new) = (scratch("renew"), Ca::new(5), Ca::new(60));
        let key = load_key(&dir.join("own-key.pem")).unwrap();
        std::fs::write(dir.join("own-cert.pem"), old.cert("own.localhost", &key)).unwrap();
        assert!(run(&dir, &new).await.read().unwrap().is_some());
        assert_eq!(new.2.load(Ordering::Relaxed), 1);
        assert_eq!(freshness(&std::fs::read_to_string(dir.join("own-cert.pem")).unwrap(), "own.localhost"), Some(true));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn one_for_another_name_is_replaced() {
        let (dir, ca) = (scratch("name"), Ca::new(60));
        let key = load_key(&dir.join("own-key.pem")).unwrap();
        std::fs::write(dir.join("own-cert.pem"), ca.cert("other.localhost", &key)).unwrap();
        assert!(run(&dir, &ca).await.read().unwrap().is_some());
        assert_eq!(ca.2.load(Ordering::Relaxed), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A full or read-only disk: the certificate is served, not ordered again.
    #[tokio::test(start_paused = true)]
    async fn one_the_disk_refuses_is_ordered_once() {
        let (dir, ca) = (scratch("unsaved"), Ca::new(60));
        let key = load_key(&dir.join("own-key.pem")).unwrap();
        // A directory where the certificate goes, which no write replaces.
        std::fs::create_dir(dir.join("own-cert.pem")).unwrap();
        let slot = Slot::default();
        let issue = |_| {
            // Bounded, or an endless loop of orders never lets the test end.
            let order = ca.2.fetch_add(1, Ordering::Relaxed);
            let chain = ca.cert("own.localhost", &key);
            async move {
                if order > 20 {
                    std::future::pending::<()>().await;
                }
                Ok(chain)
            }
        };
        let day = Duration::from_secs(24 * 60 * 60);
        let _ = tokio::time::timeout(day, keep("own.localhost", &dir, "own", &slot, issue)).await;
        assert!(slot.read().unwrap().is_some());
        assert_eq!(ca.2.load(Ordering::Relaxed), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
