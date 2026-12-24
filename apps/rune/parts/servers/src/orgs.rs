//! `lib/serverOrgs.ts`: which card a server sits in, and how its line reads.
//! Moves to `ui-machines` once that crate holds the server list.

use icu_normalizer::DecomposingNormalizerBorrowed;

use crate::model::{Kind, LinkedOrg, ServerInfo};

/// One card: an org and the servers linked to it, or `None` for those linked to none.
#[derive(Clone, Debug, PartialEq)]
pub struct Group<T> {
    pub org: Option<LinkedOrg>,
    pub items: Vec<T>,
}

/// Each org once: `first`'s (This Mac's) leads, the rest by name.
pub fn orgs_of(orgs: impl IntoIterator<Item = Option<LinkedOrg>>, first: Option<&str>) -> Vec<LinkedOrg> {
    let mut out: Vec<LinkedOrg> = Vec::new();
    for org in orgs.into_iter().flatten() {
        if !out.iter().any(|o| o.id == org.id) {
            out.push(org);
        }
    }
    out.sort_by_cached_key(|o| (Some(o.id.as_str()) != first, folded(&o.name), o.name.clone()));
    out
}

/// A name with its case and accents off, so "Émile" sits among the Es as
/// `localeCompare` has it.
fn folded(name: &str) -> String {
    let accent = |c: &char| ('\u{300}'..='\u{36f}').contains(c);
    let plain = DecomposingNormalizerBorrowed::new_nfd().normalize(name);
    plain.chars().filter(|c| !accent(c)).collect::<String>().to_lowercase()
}

/// One card per org in `orgs`' order, then "No organization". An org nothing is in draws none.
pub fn group_by_org<T>(
    items: impl IntoIterator<Item = T>,
    org_of: impl Fn(&T) -> Option<LinkedOrg>,
    orgs: &[LinkedOrg],
) -> Vec<Group<T>> {
    let mut groups: Vec<Group<T>> = orgs
        .iter()
        .map(|o| Group {
            org: Some(o.clone()),
            items: Vec::new(),
        })
        .collect();
    let mut none = Vec::new();
    for item in items {
        let org = org_of(&item).map(|o| o.id);
        let home = groups
            .iter_mut()
            .find(|g| org.is_some() && g.org.as_ref().map(|o| &o.id) == org.as_ref());
        match home {
            Some(g) => g.items.push(item),
            None => none.push(item),
        }
    }
    groups.push(Group { org: None, items: none });
    groups.retain(|g| !g.items.is_empty());
    groups
}

/// The page's org filter.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Unlinked,
    Org(String),
}

pub fn shows<T>(filter: &Filter, group: &Group<T>) -> bool {
    match filter {
        Filter::All => true,
        Filter::Unlinked => group.org.is_none(),
        Filter::Org(id) => group.org.as_ref().is_some_and(|o| o.id == *id),
    }
}

const MASK: &str = "••••";

/// An address with its host cut to four characters, since the page is
/// screenshotted and shared. The user and scheme stay.
pub fn mask_address(address: &str) -> String {
    let address = address.trim();
    let bare = address
        .strip_prefix("ssh")
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .unwrap_or(address);
    // An SSH line may carry flags (`-p 2222`); the destination is what names it.
    let words = || bare.split_whitespace();
    let text = words()
        .find(|w| w.contains('@'))
        .or_else(|| words().last())
        .unwrap_or("");
    let (scheme, rest) = text.split_at(scheme_len(text));
    let (user, host) = rest.split_at(rest.rfind('@').map_or(0, |i| i + 1));
    let host: String = host.split('/').next().unwrap_or("").chars().take(4).collect();
    format!("{scheme}{user}{host}{MASK}")
}

/// The length of a leading `wss://`, or 0.
fn scheme_len(text: &str) -> usize {
    match text.find("://") {
        Some(at) if at > 0 && text[..at].bytes().all(|b| b.is_ascii_alphabetic()) => at + 3,
        _ => 0,
    }
}

/// SSH, Dray's relay, or an address the reader pasted.
pub fn route_of(server: &ServerInfo) -> &'static str {
    if server.kind == Kind::Boat {
        return "Boat sandbox";
    }
    if server.ssh.is_some() {
        return "SSH";
    }
    let host = host_of(&server.url);
    if host.starts_with("relay.") || host.contains(".relay.") {
        "Relay"
    } else {
        "Address"
    }
}

/// Whether two addresses name one host, whatever their scheme or path.
pub fn same_host(a: &str, b: &str) -> bool {
    let host = host_of(a);
    !host.is_empty() && host == host_of(b)
}

/// The host, lowercased, or "" for what is no address.
fn host_of(url: &str) -> String {
    let at = scheme_len(url);
    if at == 0 {
        return String::new();
    }
    let authority = url[at..].split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = match host.rsplit_once(':') {
        Some((name, port)) if !host.ends_with(']') && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    host.to_lowercase()
}

/// The line under a server's name: how it connects, and where to, masked.
pub fn connects_via(server: &ServerInfo) -> String {
    let route = route_of(server);
    let address = server.ssh.as_deref().unwrap_or(&server.url);
    if server.kind == Kind::Boat || address.is_empty() {
        return route.into();
    }
    format!("{route} · {}", mask_address(address))
}

/// Why a server is not connected, as its row says it, any address inside masked.
pub fn reason_of(error: &str) -> String {
    if error
        .get(..16)
        .is_some_and(|start| start.eq_ignore_ascii_case("could not reach "))
    {
        return "Not reachable".into();
    }
    let mut out = String::new();
    let mut rest = error;
    while let Some(at) = next_socket_url(rest) {
        let end = rest[at..].find(char::is_whitespace).map_or(rest.len(), |n| at + n);
        out.push_str(&rest[..at]);
        out.push_str(&mask_address(&rest[at..end]));
        rest = &rest[end..];
    }
    out + rest
}

/// Where the next `ws://` or `wss://` with a host starts, at a word's edge.
fn next_socket_url(text: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    ["ws://", "wss://"]
        .iter()
        .flat_map(|scheme| lower.match_indices(scheme).map(|(i, s)| (i, i + s.len())))
        .filter(|(i, _)| !lower[..*i].ends_with(word))
        .filter(|(_, end)| {
            lower[*end..]
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace() && c != ':' && c != '/')
        })
        .map(|(i, _)| i)
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn org(id: &str, name: &str) -> LinkedOrg {
        LinkedOrg {
            id: id.into(),
            name: name.into(),
            slug: String::new(),
        }
    }
    fn personal() -> LinkedOrg {
        org("o1", "Personal")
    }
    fn acme() -> LinkedOrg {
        org("o2", "Acme Labs")
    }
    fn zed() -> LinkedOrg {
        org("o3", "Zed")
    }
    fn names(orgs: &[LinkedOrg]) -> Vec<&str> {
        orgs.iter().map(|o| o.name.as_str()).collect()
    }

    #[test]
    fn puts_this_macs_org_first_the_rest_by_name_each_once() {
        let all = [Some(zed()), Some(acme()), None, Some(personal()), Some(acme())];
        assert_eq!(names(&orgs_of(all, Some("o3"))), ["Zed", "Acme Labs", "Personal"]);
        let all = [Some(zed()), Some(personal()), Some(acme())];
        assert_eq!(names(&orgs_of(all, None)), ["Acme Labs", "Personal", "Zed"]);
        let all = [Some(zed()), Some(org("o4", "Émile")), Some(org("o5", "fjord"))];
        assert_eq!(names(&orgs_of(all, None)), ["Émile", "fjord", "Zed"]);
    }

    fn groups() -> Vec<Group<(&'static str, Option<LinkedOrg>)>> {
        let items = [
            ("mac", Some(personal())),
            ("nas", None),
            ("sandbox", Some(acme())),
            ("vps", Some(personal())),
        ];
        let orgs = orgs_of(items.iter().map(|i| i.1.clone()), Some("o1"));
        group_by_org(items, |i| i.1.clone(), &orgs)
    }

    #[test]
    fn draws_a_card_per_org_then_no_organization() {
        let got: Vec<_> = groups()
            .into_iter()
            .map(|g| {
                (
                    g.org.map(|o| o.name),
                    g.items.into_iter().map(|i| i.0).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (Some("Personal".into()), vec!["mac", "vps"]),
                (Some("Acme Labs".into()), vec!["sandbox"]),
                (None, vec!["nas"]),
            ]
        );
    }

    #[test]
    fn filters_to_one_org_or_to_the_unlinked() {
        let shown = |f: Filter| {
            groups()
                .into_iter()
                .filter(|g| shows(&f, g))
                .map(|g| g.org.map(|o| o.name))
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(Filter::Org("o2".into())), [Some("Acme Labs".into())]);
        assert_eq!(shown(Filter::Unlinked), [None]);
        assert_eq!(shown(Filter::All).len(), 3);
    }

    #[test]
    fn draws_no_card_for_an_org_nothing_is_in() {
        let got = group_by_org([()], |_| None, &[personal()]);
        assert_eq!(got.iter().map(|g| g.org.clone()).collect::<Vec<_>>(), [None]);
    }

    #[test]
    fn keeps_the_scheme_and_user_and_four_characters_of_the_host() {
        for (address, masked) in [
            ("ssh root@203.0.113.7", "root@203.••••"),
            ("ssh -p 2222 deploy@box.example.com", "deploy@box.••••"),
            ("wss://m7q2xk.relay.drayhq.com", "wss://m7q2••••"),
            ("ws://127.0.0.1:7317/", "ws://127.••••"),
            ("hetzner", "hetz••••"),
        ] {
            assert_eq!(mask_address(address), masked);
        }
    }

    #[test]
    fn matches_a_saved_address_to_its_own_relay_whatever_the_scheme() {
        let relay = "wss://m7q2xk.relay.drayhq.com";
        assert!(same_host(relay, "wss://m7q2xk.relay.drayhq.com/"));
        assert!(same_host(
            "https://m7q2xk.relay.drayhq.com",
            "wss://M7Q2XK.relay.drayhq.com"
        ));
        assert!(!same_host("ws://127.0.0.1:7411", relay));
        assert!(!same_host("", ""));
    }

    #[test]
    fn says_a_failed_connect_in_two_words_and_masks_any_address_in_the_rest() {
        let refused = "could not reach ws://127.0.0.1:7413: IO error: Connection refused (os error 111)";
        assert_eq!(reason_of(refused), "Not reachable");
        assert_eq!(
            reason_of("The token for wss://m7q2xk.relay.drayhq.com was refused"),
            "The token for wss://m7q2•••• was refused"
        );
        assert_eq!(reason_of("connection lost"), "connection lost");
    }

    #[test]
    fn says_the_route_and_the_masked_address_and_never_the_whole_of_it() {
        let server = |ssh: Option<&str>, url: &str, kind| ServerInfo {
            ssh: ssh.map(Into::into),
            url: url.into(),
            kind,
            ..ServerInfo::default()
        };
        for (server, line) in [
            (
                server(Some("ssh root@203.0.113.7"), "", Kind::Linux),
                "SSH · root@203.••••",
            ),
            (
                server(None, "wss://m7q2xk.relay.drayhq.com", Kind::Mac),
                "Relay · wss://m7q2••••",
            ),
            (
                server(None, "ws://10.0.0.4:7317", Kind::Linux),
                "Address · ws://10.0••••",
            ),
            (server(Some("ssh dray-sandbox"), "", Kind::Boat), "Boat sandbox"),
        ] {
            assert_eq!(connects_via(&server), line);
        }
    }
}
