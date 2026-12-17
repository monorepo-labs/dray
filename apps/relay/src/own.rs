//! The relay's own certificate, for its zone name: what a server's bridge
//! and the health check reach it on. Kept in the state directory beside its
//! key, so a restart serves at once; issued the way servers' are, and
//! renewed once a third of its life is left. Before the zone's DNS points
//! here no CA can reach port 80, so the first issue retries until it can.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rcgen::{CertificateParams, KeyPair};
use tokio_rustls::TlsAcceptor;

use crate::issuer::write_private;
use crate::{log, Relay};

const CHECK: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_MIN: Duration = Duration::from_secs(30);
const RETRY_MAX: Duration = Duration::from_secs(10 * 60);

/// Loads what is on disk, then keeps the certificate issued and fresh for
/// the life of the process.
pub async fn keep(relay: Arc<Relay>, state: PathBuf) {
    let (key_path, cert_path) = (state.join("relay-key.pem"), state.join("relay-cert.pem"));
    let key = match load_key(&key_path) {
        Ok(key) => key,
        Err(e) => return log!("own.fatal", reason = e),
    };
    if let Ok(chain) = std::fs::read_to_string(&cert_path) {
        if freshness(&chain, &relay.zone).is_some() {
            install(&relay, &chain, &key);
        }
    }
    let mut wait = RETRY_MIN;
    loop {
        let on_disk = std::fs::read_to_string(&cert_path).ok();
        let fresh = on_disk.as_deref().and_then(|c| freshness(c, &relay.zone)).unwrap_or(false);
        if fresh {
            wait = RETRY_MIN;
            tokio::time::sleep(CHECK).await;
            continue;
        }
        let csr = csr_for(&relay.zone, &key);
        let issued = match csr {
            Ok(csr) => relay.issuing.issue_own(&relay.zone, &csr).await,
            Err(e) => Err(format!("CSR: {e}")),
        };
        match issued {
            Ok(chain) => {
                if let Err(e) = write_private(&cert_path, chain.as_bytes()) {
                    log!("own.save_failed", reason = e);
                }
                install(&relay, &chain, &key);
                wait = RETRY_MIN;
            }
            Err(_) => {
                // Logged by the issuer. Waiting for DNS lands here too.
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(RETRY_MAX);
            }
        }
    }
}

/// A CSR naming `name` alone, as subject alt name and common name: a CA
/// refuses one whose subject says anything else (rcgen's default subject is
/// "rcgen self signed cert").
fn csr_for(name: &str, key: &KeyPair) -> Result<String, rcgen::Error> {
    let mut params = CertificateParams::new(vec![name.to_string()])?;
    params.distinguished_name = rcgen::DistinguishedName::new();
    params.distinguished_name.push(rcgen::DnType::CommonName, name);
    params.serialize_request(key)?.pem()
}

fn load_key(path: &Path) -> Result<KeyPair, String> {
    if let Ok(pem) = std::fs::read_to_string(path) {
        return KeyPair::from_pem(&pem).map_err(|e| format!("{}: {e}", path.display()));
    }
    let key = KeyPair::generate().map_err(|e| e.to_string())?;
    write_private(path, key.serialize_pem().as_bytes())?;
    Ok(key)
}

fn install(relay: &Relay, chain: &str, key: &KeyPair) {
    match acceptor(chain, &key.serialize_pem()) {
        Ok(acceptor) => {
            *relay.own.write().unwrap_or_else(|e| e.into_inner()) = Some(acceptor);
            log!("own.installed", name = relay.zone, expires = expiry(chain).unwrap_or_default());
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
    use super::*;

    #[tokio::test]
    async fn the_relay_negotiates_the_hybrid_post_quantum_group() {
        let key = KeyPair::generate().unwrap();
        let cert = CertificateParams::new(vec!["relay.localhost".to_string()]).unwrap().self_signed(&key).unwrap();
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
        let name = rustls::pki_types::ServerName::try_from("relay.localhost").unwrap();
        let (served, _) = tokio::join!(server.accept(a), client.connect(name, b));
        let group = served.unwrap().get_ref().1.negotiated_key_exchange_group().map(|g| g.name());
        assert_eq!(group, Some(rustls::NamedGroup::X25519MLKEM768));
    }
}
