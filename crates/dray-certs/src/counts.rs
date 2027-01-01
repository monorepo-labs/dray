//! What one address may hold at once, counted while it is held.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn ipv6_is_limited_by_its_64_and_mapped_v4_as_v4() {
        let a: SocketAddr = "[2001:db8:1:2:aaaa::1]:5".parse().unwrap();
        let b: SocketAddr = "[2001:db8:1:2:bbbb::9]:6".parse().unwrap();
        assert_eq!(ip_key(a), ip_key(b));
        assert_eq!(ip_key("[::ffff:1.2.3.4]:7".parse().unwrap()), "1.2.3.4");
    }
}
