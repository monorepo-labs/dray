//! What an address is, and what the URL bar makes of what is typed
//! (`normalizeUrl`, `browserTarget` and `lib/history.ts`).

use serde::Deserialize;
use ui_base::BrowserTarget;
use url::{Host, Url};

/// What the URL bar opens. A scheme is taken as written; `host:port` looks like
/// a scheme, so a scheme wants its `//`. Loopback hosts and bare addresses read
/// as `http`, which is what a dev server speaks. Anything that is not a host,
/// with a space in it or no dot, is a search.
pub fn normalize(input: &str) -> String {
    let s = input.trim();
    if s.is_empty() || has_scheme(s) {
        return s.into();
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or_default();
    if bare_address(host) {
        return format!("http://{s}");
    }
    if s.contains(char::is_whitespace) || !host.contains('.') {
        return format!("https://www.google.com/search?q={}", encode(s));
    }
    format!("https://{s}")
}

fn has_scheme(s: &str) -> bool {
    let known = ["about", "data", "mailto", "blob", "chrome"];
    let Some((scheme, rest)) = s.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    let named = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    named && rest.starts_with("//") || known.iter().any(|k| scheme.eq_ignore_ascii_case(k))
}

/// `localhost`, an IPv4 address or `[::1]`, with a port or without.
fn bare_address(host: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let v4 = |s: &str| s.split('.').count() == 4 && s.split('.').all(|p| p.len() <= 3 && digits(p));
    let one = |s: &str| s.eq_ignore_ascii_case("localhost") || s == "[::1]" || v4(s);
    one(host)
        || host
            .rsplit_once(':')
            .is_some_and(|(name, port)| one(name) && digits(port))
}

/// `encodeURIComponent`.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => out.push(b as char),
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// What a page the reader opened is, for the `browser_open` count: a dev server,
/// any other site, or `None` for no web page at all. Never the address itself.
pub fn target(url: &str) -> Option<BrowserTarget> {
    let u = Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let dev = match u.host()? {
        Host::Domain(d) => d == "localhost" || d.ends_with(".localhost") || d.ends_with(".local"),
        Host::Ipv4(ip) => ip.is_loopback() || ip.is_private() || ip.is_unspecified(),
        Host::Ipv6(ip) => ip.is_loopback(),
    };
    Some(if dev {
        BrowserTarget::Localhost
    } else {
        BrowserTarget::Site
    })
}

/// The port of a page on this machine's own loopback, and its scheme.
pub fn loopback(url: &str) -> Option<(Url, u16)> {
    let u = Url::parse(url).ok()?;
    let host = u.host_str()?;
    let here = ["localhost", "127.0.0.1", "0.0.0.0", "[::1]"].contains(&host);
    let port = u.port_or_known_default()?;
    (here && matches!(u.scheme(), "http" | "https")).then_some((u, port))
}

/// A page's host, for a tab whose page has no title yet.
pub fn host_of(url: &str) -> String {
    let host = Url::parse(url).ok().and_then(|u| {
        let host = u.host_str()?.to_string();
        Some(match u.port() {
            Some(port) => format!("{host}:{port}"),
            None => host,
        })
    });
    host.unwrap_or_else(|| if url.is_empty() { "New tab".into() } else { url.into() })
}

/// The address without its scheme or `www.`, which is what a reader types.
pub fn bare(url: &str) -> &str {
    let s = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    s.strip_prefix("www.").unwrap_or(s)
}

/// One page a session's browser visited, as `browser_history` answers it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub favicon: String,
    pub visits: u32,
}

/// The visits matching what is typed, best first. An address starting with the
/// text outranks one merely holding it, or a title that does; within a rank the
/// more visited lead, then the more recent, since the list comes newest first.
pub fn matching(visits: &[Visit], query: &str, limit: usize) -> Vec<Visit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let rank = |v: &Visit| {
        let at = bare(&v.url).to_lowercase();
        if at.starts_with(&q) {
            Some(0)
        } else {
            (at.contains(&q) || v.title.to_lowercase().contains(&q)).then_some(1)
        }
    };
    let mut ranked: Vec<_> = visits.iter().filter_map(|v| Some((rank(v)?, v))).collect();
    ranked.sort_by_key(|(rank, v)| (*rank, std::cmp::Reverse(v.visits)));
    ranked.into_iter().take(limit).map(|(_, v)| v.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_local_and_private_lan_hosts_are_localhost() {
        for url in [
            "http://localhost:5173/",
            "http://LOCALHOST:3000",
            "http://app.localhost:8080/x",
            "http://127.0.0.1:3000",
            "http://127.4.5.6",
            "http://[::1]:3000/",
            "http://0.0.0.0:8000",
            "http://10.0.0.7:3000",
            "http://172.16.0.1",
            "http://172.31.255.255:80",
            "http://192.168.1.20:5173",
            "http://mac-mini.local:3000",
            "https://dev.local",
        ] {
            assert_eq!(target(url), Some(BrowserTarget::Localhost), "{url}");
        }
    }

    #[test]
    fn every_other_web_page_is_a_site() {
        for url in [
            "https://example.com",
            "https://localhost.example.com",
            "http://localhost.evil.test:3000",
            "https://GitHub.com/a/b",
            "http://172.15.0.1",
            "http://172.32.0.1",
            "http://11.0.0.1",
            "http://8.8.8.8",
            "http://[2001:db8::1]/",
            "https://local.example.com",
        ] {
            assert_eq!(target(url), Some(BrowserTarget::Site), "{url}");
        }
    }

    #[test]
    fn what_is_no_web_page_is_nothing() {
        for url in ["about:blank", "data:text/html,hi", "not a url", ""] {
            assert_eq!(target(url), None, "{url}");
        }
    }

    #[test]
    fn the_url_bar_reads_what_is_typed() {
        assert_eq!(target(&normalize("localhost:5173")), Some(BrowserTarget::Localhost));
        assert_eq!(normalize("192.168.1.20:5173/app"), "http://192.168.1.20:5173/app");
        assert_eq!(normalize("example.com"), "https://example.com");
        assert_eq!(target(&normalize("[::1]:3000")), Some(BrowserTarget::Localhost));
        assert_eq!(target(&normalize("example.com")), Some(BrowserTarget::Site));
        assert_eq!(target(&normalize("how to center a div")), Some(BrowserTarget::Site));
    }

    #[test]
    fn schemes_are_kept_and_the_rest_is_searched() {
        for kept in [
            "https://a.b/c",
            "about:blank",
            "mailto:a@b.c",
            "view-source://x",
            "data:,",
        ] {
            assert_eq!(normalize(kept), kept);
        }
        assert_eq!(normalize("  "), "");
        assert_eq!(normalize("a b.c"), "https://www.google.com/search?q=a%20b.c");
        assert_eq!(normalize("naïve&co"), "https://www.google.com/search?q=na%C3%AFve%26co");
        assert_eq!(normalize("LocalHost"), "http://LocalHost");
        assert_eq!(
            normalize("example.com:8080/x y"),
            "https://www.google.com/search?q=example.com%3A8080%2Fx%20y"
        );
    }

    #[test]
    fn a_host_stands_in_for_a_title() {
        assert_eq!(host_of("https://a.test/x"), "a.test");
        assert_eq!(host_of("http://localhost:3000/"), "localhost:3000");
        assert_eq!(host_of(""), "New tab");
        assert_eq!(host_of("about:blank"), "about:blank");
    }

    fn visit(url: &str, title: &str, visits: u32) -> Visit {
        Visit {
            url: url.into(),
            title: title.into(),
            visits,
            ..Default::default()
        }
    }

    fn list() -> Vec<Visit> {
        vec![
            visit("https://docs.example.com/guide", "Example guide", 1),
            visit("https://www.github.com/monorepo-labs/dray", "dray", 3),
            visit("https://news.ycombinator.com/", "Hacker News", 1),
            visit("http://localhost:5173/", "Vite app", 9),
        ]
    }

    fn urls(visits: &[Visit], query: &str) -> Vec<String> {
        matching(visits, query, 6).into_iter().map(|v| v.url).collect()
    }

    #[test]
    fn an_address_starting_with_the_text_ranks_first() {
        assert_eq!(urls(&list(), "git"), ["https://www.github.com/monorepo-labs/dray"]);
        assert_eq!(urls(&list(), "local")[0], "http://localhost:5173/");
    }

    #[test]
    fn matches_inside_the_address_and_title_rank_below_a_prefix() {
        let news = [visit("https://a.test/news", "", 1), visit("https://news.test/", "", 1)];
        assert_eq!(urls(&news, "news"), ["https://news.test/", "https://a.test/news"]);
        assert_eq!(urls(&list(), "hacker"), ["https://news.ycombinator.com/"]);
    }

    #[test]
    fn the_more_visited_leads_within_a_rank() {
        let two = [visit("https://ab.test/", "", 1), visit("https://ac.test/", "", 5)];
        assert_eq!(urls(&two, "a"), ["https://ac.test/", "https://ab.test/"]);
    }

    #[test]
    fn blank_text_matches_nothing_and_the_list_is_capped() {
        assert!(urls(&list(), "  ").is_empty());
        assert_eq!(matching(&list(), "e", 2).len(), 2);
    }
}
