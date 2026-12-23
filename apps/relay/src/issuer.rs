//! Certificates for servers' addresses, and the relay's own. A server sends
//! a CSR for its `<id>.<zone>` over its authenticated bridge and keeps the
//! private key; the relay gets it signed and hands back the chain, so it can
//! route a visitor's traffic and never read it.
//!
//! In production that is ACME over HTTP-01, answered on this relay's own
//! port 80: ZeroSSL first (no published rate limits, an EAB-bound account),
//! Let's Encrypt if ZeroSSL fails or stalls (50 new certificates a week per
//! registered domain, so a backup only). HTTP-01 means no DNS writes and no
//! DNS token: the zone is two static records pointing here. For tests, a
//! local CA whose certificate the client is told to trust. The ACME half is
//! `crates/dray-certs`, which the MCP service gets its certificate from too.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use dray_certs::Acme;
use rcgen::{CertificateParams, CertificateSigningRequestParams, KeyPair, SanType};

use crate::log;

pub enum Issuer {
    Dev(Dev),
    Acme(Acme),
    /// No way to issue: servers already holding a certificate still work.
    None,
}

/// How often one server may ask: a server keeps its certificate across
/// restarts, so five a day is a broken one, not a busy one.
const PER_SERVER_PER_DAY: usize = 5;
/// One address: a new server id costs nothing to make, so this is what bounds
/// farming certificates under our zone. Room for an office switching over.
const PER_IP_PER_DAY: usize = 20;
/// Everyone together: switch-over day puts every server with Remote access on
/// through here within hours. ZeroSSL publishes no limit; Let's Encrypt, the
/// backup, allows 300 orders per 3 hours and 50 certificates a week for the
/// whole of drayhq.com, so a ZeroSSL outage that day spends it fast.
const ALL_PER_HOUR: usize = 1200;
/// Orders running at once: each holds an HTTP-01 challenge open ~20s.
const IN_FLIGHT: usize = 16;

#[derive(Default)]
pub struct Limits {
    in_flight: HashSet<String>,
    by_server: HashMap<String, Vec<Instant>>,
    by_ip: HashMap<String, Vec<Instant>>,
    all: Vec<Instant>,
}

pub struct Issuing {
    pub issuer: Issuer,
    limits: Mutex<Limits>,
}

impl Issuing {
    /// Wraps `issuer` in the limits, which start empty: a restart forgives everyone.
    pub fn new(issuer: Issuer) -> Self {
        Self { issuer, limits: Mutex::default() }
    }

    /// Signs a server's `csr` for its `hostname`, within the limits above.
    pub async fn issue(&self, id: &str, ip: &str, hostname: &str, csr: &str) -> Result<String, String> {
        let checked = check_csr(hostname, csr)?;
        self.admit(id, ip)?;
        let started = Instant::now();
        let issued = self.sign(hostname, &checked).await;
        self.limits.lock().unwrap_or_else(|e| e.into_inner()).in_flight.remove(id);
        match &issued {
            Ok(_) => log!("cert.issued", id = id, after_ms = started.elapsed().as_millis()),
            Err(e) => log!("cert.failed", id = id, after_ms = started.elapsed().as_millis(), reason = e),
        }
        issued
    }

    /// Signs the relay's own `csr` for its zone, with no limit: it asks
    /// once at start and then only to renew.
    pub async fn issue_own(&self, zone: &str, csr: &str) -> Result<String, String> {
        let checked = check_csr(zone, csr)?;
        let started = Instant::now();
        let issued = self.sign(zone, &checked).await;
        match &issued {
            Ok(_) => log!("cert.own_issued", name = zone, after_ms = started.elapsed().as_millis()),
            Err(e) => log!("cert.own_failed", name = zone, after_ms = started.elapsed().as_millis(), reason = e),
        }
        issued
    }

    async fn sign(&self, name: &str, (csr, der): &(CertificateSigningRequestParams, Vec<u8>)) -> Result<String, String> {
        match &self.issuer {
            Issuer::Dev(dev) => dev.sign(csr),
            Issuer::Acme(acme) => acme.issue(name, der).await,
            Issuer::None => Err("this relay issues no certificates".into()),
        }
    }

    fn admit(&self, id: &str, ip: &str) -> Result<(), String> {
        let mut limits = self.limits.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let day = Duration::from_secs(86_400);
        limits.all.retain(|t| now.duration_since(*t) < Duration::from_secs(3600));
        limits.by_server.retain(|_, v| {
            v.retain(|t| now.duration_since(*t) < day);
            !v.is_empty()
        });
        limits.by_ip.retain(|_, v| {
            v.retain(|t| now.duration_since(*t) < day);
            !v.is_empty()
        });
        if limits.by_server.get(id).is_some_and(|v| v.len() >= PER_SERVER_PER_DAY) {
            return Err("too many certificates for this server today".into());
        }
        if limits.by_ip.get(ip).is_some_and(|v| v.len() >= PER_IP_PER_DAY) {
            return Err("too many certificates for this address today".into());
        }
        if limits.all.len() >= ALL_PER_HOUR || limits.in_flight.len() >= IN_FLIGHT {
            return Err("the relay is issuing too many certificates; try again later".into());
        }
        if !limits.in_flight.insert(id.to_string()) {
            return Err("already issuing for this server".into());
        }
        // Counted only once admitted, so a busy relay costs no one a turn.
        limits.by_server.entry(id.to_string()).or_default().push(now);
        limits.by_ip.entry(ip.to_string()).or_default().push(now);
        limits.all.push(now);
        Ok(())
    }
}

/// A CSR naming exactly `name`, its signature checked. Anything else is
/// refused: a server gets its own name and no other.
fn check_csr(name: &str, pem: &str) -> Result<(CertificateSigningRequestParams, Vec<u8>), String> {
    let csr = CertificateSigningRequestParams::from_pem(pem).map_err(|e| format!("bad CSR: {e}"))?;
    let (_, der) = x509_parser::pem::parse_x509_pem(pem.as_bytes()).map_err(|e| format!("bad CSR: {e}"))?;
    if let [SanType::DnsName(got)] = csr.params.subject_alt_names.as_slice() {
        if got.as_str() != name {
            return Err(format!("the CSR must name {name} alone, not {}", got.as_str()));
        }
    } else {
        return Err(format!("the CSR must name {name} alone"));
    }
    // A CA reads the subject too, and refuses an order it does not match.
    use x509_parser::prelude::FromDer;
    let (_, request) = x509_parser::certification_request::X509CertificationRequest::from_der(&der.contents)
        .map_err(|e| format!("bad CSR: {e}"))?;
    let common = request.certification_request_info.subject.iter_common_name().next().and_then(|cn| cn.as_str().ok());
    match common {
        None => Ok((csr, der.contents)),
        Some(cn) if cn == name => Ok((csr, der.contents)),
        Some(cn) => Err(format!("the CSR's common name must be {name}, not {cn}")),
    }
}

/// A local CA, made on first start in `dir` (`ca.pem`, `ca-key.pem`).
pub struct Dev {
    key: KeyPair,
    params: CertificateParams,
    days: i64,
}

impl Dev {
    /// Loads the CA from `dir`, or makes one there, so tests can trust a file that stays put.
    pub fn open(dir: PathBuf, days: i64) -> Result<Self, String> {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let (cert_path, key_path) = (dir.join("ca.pem"), dir.join("ca-key.pem"));
        let key = match std::fs::read_to_string(&key_path) {
            Ok(pem) => KeyPair::from_pem(&pem).map_err(|e| e.to_string())?,
            Err(_) => {
                let key = KeyPair::generate().map_err(|e| e.to_string())?;
                std::fs::write(&key_path, key.serialize_pem()).map_err(|e| e.to_string())?;
                key
            }
        };
        let mut params = CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        params.distinguished_name.push(rcgen::DnType::CommonName, "Dray relay dev CA");
        params.key_usages = vec![rcgen::KeyUsagePurpose::KeyCertSign, rcgen::KeyUsagePurpose::CrlSign];
        if !cert_path.exists() {
            let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
            std::fs::write(&cert_path, cert.pem()).map_err(|e| e.to_string())?;
        }
        log!("issuer.dev", ca = cert_path.display(), days = days);
        Ok(Self { key, params, days })
    }

    fn sign(&self, csr: &CertificateSigningRequestParams) -> Result<String, String> {
        let mut csr = CertificateSigningRequestParams { params: csr.params.clone(), public_key: csr.public_key.clone() };
        let now = time::OffsetDateTime::now_utc();
        csr.params.not_before = now - time::Duration::hours(1);
        csr.params.not_after = now + time::Duration::days(self.days);
        let issuer = rcgen::Issuer::from_params(&self.params, &self.key);
        csr.signed_by(&issuer).map(|c| c.pem()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csr_for(names: &[&str]) -> (String, KeyPair) {
        let key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::new(names.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        params.distinguished_name = rcgen::DistinguishedName::new();
        params.distinguished_name.push(rcgen::DnType::CommonName, names[0]);
        (params.serialize_request(&key).unwrap().pem().unwrap(), key)
    }

    #[test]
    fn a_csr_with_a_stray_common_name_is_refused() {
        let key = KeyPair::generate().unwrap();
        // rcgen's default subject, which both CAs refused.
        let params = CertificateParams::new(vec!["abc.relay.localhost".to_string()]).unwrap();
        let pem = params.serialize_request(&key).unwrap().pem().unwrap();
        assert!(check_csr("abc.relay.localhost", &pem).unwrap_err().contains("common name"));
    }

    #[test]
    fn a_csr_must_name_its_own_host_alone() {
        let host = "abc.relay.localhost";
        assert!(check_csr(host, &csr_for(&["abc.relay.localhost"]).0).is_ok());
        assert!(check_csr(host, &csr_for(&["xyz.relay.localhost"]).0).is_err(), "another server's name");
        assert!(check_csr(host, &csr_for(&["*.abc.relay.localhost"]).0).is_err(), "a wildcard");
        assert!(check_csr(host, &csr_for(&["abc.relay.localhost", "drayhq.com"]).0).is_err(), "a name besides");
        assert!(check_csr(host, "not a csr").is_err());
    }

    #[test]
    fn the_dev_ca_signs_what_it_is_asked() {
        let dir = std::env::temp_dir().join(format!("relay-ca-{}", std::process::id()));
        let dev = Dev::open(dir.clone(), 90).unwrap();
        let (pem, _key) = csr_for(&["abc.relay.localhost"]);
        let chain = dev.sign(&check_csr("abc.relay.localhost", &pem).unwrap().0).unwrap();
        let (_, der) = x509_parser::pem::parse_x509_pem(chain.as_bytes()).unwrap();
        let cert = der.parse_x509().unwrap();
        assert!(cert.issuer().to_string().contains("Dray relay dev CA"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn limits_hold_one_at_a_time_and_a_daily_cap() {
        let issuing = Issuing::new(Issuer::None);
        let clear = || issuing.limits.lock().unwrap().in_flight.clear();
        assert!(issuing.admit("a", "1.1.1.1").is_ok());
        assert!(issuing.admit("a", "1.1.1.1").is_err(), "one in flight");
        assert!(issuing.admit("b", "1.1.1.1").is_ok(), "another server is not held up");
        for _ in 0..PER_SERVER_PER_DAY {
            clear();
            let _ = issuing.admit("c", "2.2.2.2");
        }
        clear();
        assert!(issuing.admit("c", "2.2.2.2").is_err(), "five a day");
    }

    #[test]
    fn one_address_making_new_servers_is_capped() {
        let issuing = Issuing::new(Issuer::None);
        for n in 0..PER_IP_PER_DAY {
            issuing.limits.lock().unwrap().in_flight.clear();
            assert!(issuing.admit(&format!("s{n}"), "3.3.3.3").is_ok());
        }
        issuing.limits.lock().unwrap().in_flight.clear();
        assert!(issuing.admit("fresh", "3.3.3.3").is_err(), "a new id is no way round it");
        assert!(issuing.admit("fresh", "4.4.4.4").is_ok());
    }

    #[test]
    fn orders_at_once_are_capped_without_spending_a_turn() {
        let issuing = Issuing::new(Issuer::None);
        for n in 0..IN_FLIGHT {
            assert!(issuing.admit(&format!("s{n}"), &format!("10.0.0.{n}")).is_ok());
        }
        assert!(issuing.admit("late", "10.0.1.1").is_err());
        assert!(issuing.limits.lock().unwrap().by_server.get("late").is_none(), "refused for being busy costs nothing");
    }
}
