//! Abuse limits, now that any Dray server may attach. Sized for one 2-vCPU,
//! 3.7 GB, 500 Mbps box; each number says what it protects. Everything is in
//! memory, so a restart forgives everyone, which a drain makes harmless.
//!
//! An address is limited by its /64 for IPv6, since one host is handed a
//! whole /64 and would otherwise get a fresh bucket per address.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};

use crate::log;

/// Every connection on 443 at once, visitors and bridges together: under the
/// unit's 65536 file descriptors, with room for the relay's own.
pub const CONNECTIONS: usize = 40_000;
/// Connections one address may hold before its ClientHello is read: the
/// slow-handshake attack, which [`HELLO_TIMEOUT`](crate::visitor) bounds in time.
pub const PENDING_PER_IP: usize = 32;
/// Bridges at once: ~100 KB each with TLS and buffers, so ~1.5 GB at most.
pub const BRIDGES: usize = 15_000;
/// Servers behind one address: an office, a VPS host's NAT.
pub const BRIDGES_PER_IP: usize = 100;
/// Visitors one address holds at once, across every server.
pub const STREAMS_PER_IP: usize = 64;
/// Bytes a second through one server's bridge, both ways together: 64 Mbit/s,
/// so eight busy servers cannot take the box's whole 500 Mbps.
pub const BYTES_PER_SEC: f64 = 8.0 * 1024.0 * 1024.0;
const BYTES_BURST: f64 = 16.0 * 1024.0 * 1024.0;
/// Addresses remembered per server as [`Proven`], the oldest forgotten first.
pub const PROVEN_PER_SERVER: usize = 32;
/// How long an address stays proven after its last stream that proved it.
pub const PROVEN_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// Tokens a second, and how many may be saved up.
#[derive(Clone, Copy)]
pub struct Rate {
    pub per_sec: f64,
    pub burst: f64,
}

/// A server reconnecting backs off to every 8s, so 60 attaches a minute from
/// one address is a whole office restarting at once.
pub const ATTACH_PER_IP: Rate = Rate { per_sec: 1.0, burst: 60.0 };
/// One server: a flapping network, not a loop.
pub const ATTACH_PER_SERVER: Rate = Rate { per_sec: 1.0 / 3.0, burst: 20.0 };
/// New visitors from one address: a phone opening, file fetches, retries.
pub const STREAMS_PER_IP_RATE: Rate = Rate { per_sec: 2.0, burst: 60.0 };
/// New visitors to one server, from everyone.
pub const STREAMS_PER_SERVER_RATE: Rate = Rate { per_sec: 10.0, burst: 200.0 };

/// The key an address is limited under: IPv4 whole, IPv6 by its /64.
pub fn ip_key(addr: SocketAddr) -> String {
    match addr.ip() {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
    }
}

/// Token buckets by key, swept of full ones so the map holds only the busy.
pub struct Buckets {
    rate: Rate,
    map: Mutex<HashMap<String, (f64, Instant)>>,
}

impl Buckets {
    /// Buckets that all fill at `rate`; a key's bucket starts full.
    pub fn new(rate: Rate) -> Self {
        Self { rate, map: Mutex::default() }
    }

    /// Takes one token for `key`, or answers false with none left.
    pub fn take(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let (tokens, at) = map.entry(key.to_string()).or_insert((self.rate.burst, now));
        *tokens = (*tokens + now.duration_since(*at).as_secs_f64() * self.rate.per_sec).min(self.rate.burst);
        *at = now;
        if *tokens < 1.0 {
            return false;
        }
        *tokens -= 1.0;
        true
    }

    fn sweep(&self) {
        let now = Instant::now();
        let rate = self.rate;
        self.map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, (tokens, at)| *tokens + now.duration_since(*at).as_secs_f64() * rate.per_sec < rate.burst);
    }
}

/// Live counts by key, each held by a [`Held`] that gives it back on drop.
pub struct Counts {
    max: usize,
    map: Arc<Mutex<HashMap<String, usize>>>,
}

pub struct Held {
    key: String,
    map: Arc<Mutex<HashMap<String, usize>>>,
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = map.get_mut(&self.key) {
            *n -= 1;
            if *n == 0 {
                map.remove(&self.key);
            }
        }
    }
}

impl Counts {
    /// Counts that each stop at `max`.
    pub fn new(max: usize) -> Self {
        Self { max, map: Arc::default() }
    }

    /// One more for `key`, or `None` at the limit.
    pub fn hold(&self, key: &str) -> Option<Held> {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let n = map.entry(key.to_string()).or_insert(0);
        if *n >= self.max {
            if *n == 0 {
                map.remove(key);
            }
            return None;
        }
        *n += 1;
        Some(Held { key: key.to_string(), map: self.map.clone() })
    }
}

/// One server's bytes a second, both ways: a sender over its share waits.
pub struct Throttle {
    state: tokio::sync::Mutex<(f64, tokio::time::Instant)>,
}

impl Default for Throttle {
    fn default() -> Self {
        Self { state: tokio::sync::Mutex::new((BYTES_BURST, tokio::time::Instant::now())) }
    }
}

impl Throttle {
    /// Spends `n` bytes, sleeping first while the bucket is in debt.
    pub async fn spend(&self, n: usize) {
        let wait = {
            let mut state = self.state.lock().await;
            let now = tokio::time::Instant::now();
            let (tokens, at) = &mut *state;
            *tokens = (*tokens + now.duration_since(*at).as_secs_f64() * BYTES_PER_SEC).min(BYTES_BURST);
            *at = now;
            *tokens -= n as f64;
            (*tokens < 0.0).then(|| Duration::from_secs_f64(-*tokens / BYTES_PER_SEC))
        };
        if let Some(wait) = wait {
            tokio::time::sleep(wait).await;
        }
    }
}

/// Server ids and addresses refused outright, one per line in
/// `<state>/blocked` (`#` starts a comment), read again within 30s of an
/// edit: the answer to a report of abuse, with no restart.
#[derive(Default)]
pub struct Blocked {
    set: RwLock<HashSet<String>>,
}

impl Blocked {
    /// Whether `key`, a server id or an [`ip_key`], is blocked.
    pub fn has(&self, key: &str) -> bool {
        self.set.read().unwrap_or_else(|e| e.into_inner()).contains(key)
    }

    fn load(&self, text: &str) {
        let set = text
            .lines()
            .map(|l| l.split('#').next().unwrap_or("").trim())
            .filter(|l| !l.is_empty())
            .map(|l| match l.parse::<IpAddr>() {
                Ok(ip) => ip_key(SocketAddr::new(ip, 0)),
                Err(_) => l.to_ascii_lowercase(),
            })
            .collect::<HashSet<_>>();
        let n = set.len();
        *self.set.write().unwrap_or_else(|e| e.into_inner()) = set;
        log!("blocked.loaded", entries = n);
    }
}

/// Addresses that have held a stream to a server past its token check, by
/// server: that server's own phones and Macs. A flood from fresh addresses
/// cannot join them, since nothing unauthenticated lives that long, so a
/// proven address skips the server's shared arrival rate and, with the
/// server full, takes the slot of its youngest unproven stream.
#[derive(Default)]
pub struct Proven {
    map: Mutex<HashMap<String, Vec<(String, Instant)>>>,
}

impl Proven {
    /// `ip` held a stream to `id` past [`PROVEN_AFTER`](crate::guard::PROVEN_AFTER).
    pub fn remember(&self, id: &str, ip: &str) {
        self.remember_at(id, ip, Instant::now());
    }

    fn remember_at(&self, id: &str, ip: &str, now: Instant) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let list = map.entry(id.to_string()).or_default();
        list.retain(|(kept, _)| kept != ip);
        list.push((ip.to_string(), now));
        if list.len() > PROVEN_PER_SERVER {
            list.remove(0);
        }
    }

    pub fn has(&self, id: &str, ip: &str) -> bool {
        self.has_at(id, ip, Instant::now())
    }

    fn has_at(&self, id: &str, ip: &str, now: Instant) -> bool {
        let map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        map.get(id).is_some_and(|list| list.iter().any(|(kept, at)| kept == ip && now.duration_since(*at) < PROVEN_FOR))
    }

    fn sweep(&self, now: Instant) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, list| {
            list.retain(|(_, at)| now.duration_since(*at) < PROVEN_FOR);
            !list.is_empty()
        });
    }
}

/// Every limit the relay holds, in one place.
pub struct Limits {
    pub connections: Arc<tokio::sync::Semaphore>,
    pub pending: Counts,
    pub bridges_per_ip: Counts,
    pub streams_per_ip: Counts,
    pub attach_ip: Buckets,
    pub attach_server: Buckets,
    pub stream_ip: Buckets,
    pub stream_server: Buckets,
    pub blocked: Blocked,
    pub proven: Proven,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections: Arc::new(tokio::sync::Semaphore::new(CONNECTIONS)),
            pending: Counts::new(PENDING_PER_IP),
            bridges_per_ip: Counts::new(BRIDGES_PER_IP),
            streams_per_ip: Counts::new(STREAMS_PER_IP),
            attach_ip: Buckets::new(ATTACH_PER_IP),
            attach_server: Buckets::new(ATTACH_PER_SERVER),
            stream_ip: Buckets::new(STREAMS_PER_IP_RATE),
            stream_server: Buckets::new(STREAMS_PER_SERVER_RATE),
            blocked: Blocked::default(),
            proven: Proven::default(),
        }
    }
}

impl Limits {
    /// Sweeps idle buckets each minute and rereads the blocklist on a change.
    pub async fn keep(self: Arc<Self>, blocklist: PathBuf) {
        let mut seen: Option<SystemTime> = None;
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        loop {
            tick.tick().await;
            for b in [&self.attach_ip, &self.attach_server, &self.stream_ip, &self.stream_server] {
                b.sweep();
            }
            self.proven.sweep(Instant::now());
            let modified = std::fs::metadata(&blocklist).and_then(|m| m.modified()).ok();
            if modified != seen {
                seen = modified;
                self.blocked.load(&std::fs::read_to_string(&blocklist).unwrap_or_default());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bucket_lets_its_burst_through_then_refuses() {
        let b = Buckets::new(Rate { per_sec: 0.0001, burst: 3.0 });
        assert!(b.take("a") && b.take("a") && b.take("a"));
        assert!(!b.take("a"));
        assert!(b.take("b"), "one key's spending is not another's");
    }

    #[test]
    fn a_count_is_given_back_on_drop() {
        let c = Counts::new(2);
        let one = c.hold("a").unwrap();
        let _two = c.hold("a").unwrap();
        assert!(c.hold("a").is_none());
        drop(one);
        assert!(c.hold("a").is_some());
    }

    #[test]
    fn an_address_is_proven_for_its_server_alone_for_a_day() {
        let p = Proven::default();
        let t = Instant::now();
        p.remember_at("srv", "1.2.3.4", t);
        assert!(p.has_at("srv", "1.2.3.4", t + Duration::from_secs(3600)));
        assert!(!p.has_at("other", "1.2.3.4", t), "proven for one server only");
        assert!(!p.has_at("srv", "5.6.7.8", t));
        assert!(!p.has_at("srv", "1.2.3.4", t + PROVEN_FOR), "forgotten after a day");
        p.sweep(t + PROVEN_FOR);
        assert!(p.map.lock().unwrap().is_empty(), "swept");
    }

    #[test]
    fn a_server_keeps_its_newest_proven_addresses() {
        let p = Proven::default();
        let t = Instant::now();
        for i in 0..=PROVEN_PER_SERVER {
            p.remember_at("srv", &format!("10.0.0.{i}"), t);
        }
        assert!(!p.has_at("srv", "10.0.0.0", t), "the oldest gives way");
        assert!(p.has_at("srv", &format!("10.0.0.{PROVEN_PER_SERVER}"), t));
        p.remember_at("srv", "10.0.0.5", t);
        assert_eq!(p.map.lock().unwrap()["srv"].len(), PROVEN_PER_SERVER, "proving again is no new entry");
    }

    #[test]
    fn ipv6_is_limited_by_its_64_and_mapped_v4_as_v4() {
        let a: SocketAddr = "[2001:db8:1:2:aaaa::1]:5".parse().unwrap();
        let b: SocketAddr = "[2001:db8:1:2:bbbb::9]:6".parse().unwrap();
        assert_eq!(ip_key(a), ip_key(b));
        assert_eq!(ip_key("[::ffff:1.2.3.4]:7".parse().unwrap()), "1.2.3.4");
    }

    #[test]
    fn the_blocklist_takes_ids_and_addresses() {
        let b = Blocked::default();
        b.load("# abuse report\nabcdefghij234567\n1.2.3.4  # spam\n2001:db8:1:2::5\n");
        assert!(b.has("abcdefghij234567"));
        assert!(b.has("1.2.3.4"));
        assert!(b.has("2001:db8:1:2::/64"));
        assert!(!b.has("5.6.7.8"));
    }
}
