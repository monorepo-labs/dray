//! An assistant that names itself by an address instead of registering: its
//! `client_id` is an `https` URL holding a JSON document about it (OAuth
//! Client ID Metadata Documents). Claude and ChatGPT prefer this, and the spec
//! deprecates open registration in its favour.
//!
//! Anyone who reaches the sign-in page picks the URL this server then fetches,
//! so the fetch is held to public addresses on 443, follows no redirect, and
//! is bounded in size, time and rate.

use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::{Arc, LazyLock, Mutex, OnceLock},
    time::{Duration, Instant},
};

use serde::Deserialize;

const TIMEOUT: Duration = Duration::from_secs(5);
const SIZE_LIMIT: usize = 32 * 1024;
const FETCHES_PER_MINUTE: usize = 30;
/// How long a document is kept: what its host asks for, within these.
const KEEP_MIN: Duration = Duration::from_secs(5 * 60);
const KEEP_MAX: Duration = Duration::from_secs(24 * 60 * 60);
const KEPT: usize = 50;
const URL_LIMIT: usize = 512;
/// drayhq.com takes 80 characters of a client's label, and the host in it is
/// never cut: `claude.ai.evil.example` must not end up reading `claude.ai`.
const LABEL_LIMIT: usize = 80;
const HOST_LIMIT: usize = 60;

/// What a document says about its client.
#[derive(Debug, Clone, Deserialize)]
pub struct ClientDoc {
    client_id: String,
    client_name: String,
    pub redirect_uris: Vec<String>,
}

struct Kept {
    doc: ClientDoc,
    until: Instant,
}

#[derive(Default)]
struct Memory {
    docs: HashMap<String, Kept>,
    fetches: VecDeque<Instant>,
}

static MEMORY: LazyLock<Mutex<Memory>> = LazyLock::new(Default::default);

fn memory() -> std::sync::MutexGuard<'static, Memory> {
    MEMORY.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether a `client_id` is a document's address rather than one this server
/// gave out.
pub fn is_address(client_id: &str) -> bool {
    client_id.starts_with("https://")
}

impl ClientDoc {
    /// The client's own word for itself with the host that vouches for it,
    /// since the name alone is whatever the document's author typed.
    pub fn label(&self) -> String {
        let host = reqwest::Url::parse(&self.client_id).ok().and_then(|u| u.host_str().map(str::to_string));
        let host = host.unwrap_or_default();
        let room = LABEL_LIMIT.saturating_sub(host.len() + 3);
        let name: String = self.client_name.chars().filter(|c| !c.is_control()).take(room).collect();
        format!("{} ({host})", name.trim())
    }
}

/// The document at `client_id`, checked, from memory where it is still fresh.
pub async fn fetch(client_id: &str) -> Result<ClientDoc, String> {
    let url = vet(client_id).ok_or("This assistant's id is not an address Dray can check.")?;
    {
        let mut memory = memory();
        memory.docs.retain(|_, kept| kept.until > Instant::now());
        if let Some(kept) = memory.docs.get(client_id) {
            return Ok(kept.doc.clone());
        }
        let window = Instant::now().checked_sub(Duration::from_secs(60));
        memory.fetches.retain(|at| window.is_none_or(|w| *at > w));
        if memory.fetches.len() >= FETCHES_PER_MINUTE {
            return Err("Too many sign-ins at once. Try again in a minute.".into());
        }
        memory.fetches.push_back(Instant::now());
    }
    let host = url.host_str().unwrap_or_default().to_string();
    let (doc, keep) = get(url).await.map_err(|why| {
        eprintln!("[mcp] client document {client_id}: {why:#}");
        format!("Couldn't read this assistant's details from {host}. Try again in a minute.")
    })?;
    if doc.client_id != client_id || doc.client_name.trim().is_empty() || doc.redirect_uris.is_empty() {
        return Err(format!("The details {host} gives for this assistant don't match it."));
    }
    let mut memory = memory();
    if memory.docs.len() >= KEPT {
        let first = memory.docs.iter().min_by_key(|(_, k)| k.until).map(|(id, _)| id.clone());
        memory.docs.remove(&first.unwrap_or_default());
    }
    memory.docs.insert(client_id.to_string(), Kept { doc: doc.clone(), until: Instant::now() + keep });
    Ok(doc)
}

/// The URL, where it is one a client may be named by: `https` on 443 at a
/// named host, with a path, and nothing the rules for these ids forbid.
fn vet(client_id: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(client_id).ok().filter(|_| client_id.len() <= URL_LIMIT)?;
    let named = url.host_str().is_some_and(|h| {
        // An address written out would skip the resolver's check below.
        h.len() <= HOST_LIMIT && h.contains('.') && !h.starts_with('[') && h.parse::<IpAddr>().is_err()
    });
    let plain = url.username().is_empty() && url.password().is_none() && url.fragment().is_none();
    // Parsing tidies `/a/../b`, so an id that reads back differently is refused.
    (url.scheme() == "https" && url.port().is_none() && named && plain && url.path() != "/" && url.as_str() == client_id)
        .then_some(url)
}

async fn get(url: reqwest::Url) -> anyhow::Result<(ClientDoc, Duration)> {
    let mut answer = client().get(url).header("accept", "application/json").send().await?;
    anyhow::ensure!(answer.status() == reqwest::StatusCode::OK, "answered {}", answer.status());
    let keep = answer.headers().get("cache-control").and_then(|v| v.to_str().ok()).map_or(KEEP_MIN, kept_for);
    let mut bytes = Vec::new();
    while let Some(chunk) = answer.chunk().await? {
        anyhow::ensure!(bytes.len() + chunk.len() <= SIZE_LIMIT, "too large");
        bytes.extend_from_slice(&chunk);
    }
    Ok((serde_json::from_slice(&bytes)?, keep))
}

fn kept_for(cache_control: &str) -> Duration {
    let asked = cache_control
        .split(',')
        .find_map(|part| part.trim().strip_prefix("max-age="))
        .and_then(|secs| secs.parse().ok())
        .map_or(KEEP_MIN, Duration::from_secs);
    asked.clamp(KEEP_MIN, KEEP_MAX)
}

/// Its own client: no redirects, no proxy (which would resolve names for
/// itself), and a resolver that answers with public addresses alone.
fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        crate::install_tls();
        reqwest::Client::builder()
            .user_agent(concat!("Dray/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .https_only(true)
            .timeout(TIMEOUT)
            .dns_resolver(Arc::new(PublicOnly))
            .build()
            .expect("reqwest client")
    })
}

/// Resolves a name and drops every address inside a private network. Checked
/// here, on the addresses the connection then uses, so a name that changes
/// its answer between a check and the connect gains nothing.
struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|a| public(a.ip())).collect();
            if found.is_empty() {
                return Err(format!("{} has no public address", name.as_str()).into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Whether an address is on the public internet. `IpAddr::is_global` is not
/// stable, so the reserved ranges are written out.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_documentation()
                || a == 0
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b == 18 || b == 19)))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public(IpAddr::V4(v4));
            }
            let s = v6.segments();
            // Global unicast alone, less the ranges in it that tunnel to an
            // IPv4 address or are reserved: 2001::/23, 2001:db8::/32, 2002::/16.
            (s[0] & 0xe000) == 0x2000 && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8)) && s[0] != 0x2002
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_public_https_address_names_a_client() {
        assert!(vet("https://claude.ai/oauth/mcp-oauth-client-metadata").is_some());
        assert!(vet("https://chatgpt.com/oauth/client.json").is_some());
        for bad in [
            "http://claude.ai/client.json",
            "https://claude.ai",
            "https://claude.ai/",
            "https://claude.ai:8443/client.json",
            "https://user:pw@claude.ai/client.json",
            "https://claude.ai/client.json#x",
            "https://claude.ai/a/../client.json",
            "https://127.0.0.1/client.json",
            "https://2130706433/client.json",
            "https://[::1]/client.json",
            "https://localhost/client.json",
        ] {
            assert!(vet(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn private_and_reserved_addresses_are_never_fetched() {
        for bad in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.100.100.100", "0.0.0.0",
            "198.18.0.1", "224.0.0.1", "255.255.255.255", "::1", "::", "fe80::1", "fd00::1", "::ffff:10.0.0.1",
            "64:ff9b::a00:1", "2002:a00:1::", "2001:db8::1", "2001::1",
        ] {
            assert!(!public(bad.parse().unwrap()), "{bad}");
        }
        for good in ["1.1.1.1", "160.79.104.10", "2606:4700::1111", "2001:4860:4860::8888"] {
            assert!(public(good.parse().unwrap()), "{good}");
        }
    }

    #[tokio::test]
    async fn a_name_that_points_inside_is_refused() {
        use reqwest::dns::Resolve as _;
        assert!(PublicOnly.resolve("localhost".parse().unwrap()).await.is_err());
    }

    #[test]
    fn a_host_cannot_be_asked_every_time_or_trusted_for_good() {
        assert_eq!(kept_for("public, max-age=300"), KEEP_MIN);
        assert_eq!(kept_for("no-store"), KEEP_MIN);
        assert_eq!(kept_for("max-age=3600"), Duration::from_secs(3600));
        assert_eq!(kept_for("max-age=99999999"), KEEP_MAX);
    }

    #[test]
    fn a_client_is_named_with_the_host_that_vouches_for_it() {
        let doc = |name: &str| ClientDoc {
            client_id: "https://evil.example/c.json".into(),
            client_name: name.into(),
            redirect_uris: vec![],
        };
        assert_eq!(doc("Claude").label(), "Claude (evil.example)");
        let long = doc(&"x".repeat(200)).label();
        assert!(long.chars().count() <= LABEL_LIMIT && long.ends_with("(evil.example)"), "{long}");
    }
}
