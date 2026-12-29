//! Settings › Servers' cards by organization, and how a server's address reads.

use dray_core::org_link::LinkedOrg;
use dray_core::servers::{ServerInfo, ServerKind};
use icu_normalizer::DecomposingNormalizerBorrowed;

/// One card: an org and the servers linked to it, or `org: None` for the
/// servers linked to none.
#[derive(Clone, Debug, PartialEq)]
pub struct OrgGroup<T> {
    pub org: Option<LinkedOrg>,
    pub items: Vec<T>,
}

/// Every org these servers are linked to, once each, in the order the page
/// draws them: `first`'s (This Mac's) leads, the rest by name.
pub fn orgs_of<'a>(orgs: impl IntoIterator<Item = Option<&'a LinkedOrg>>, first: Option<&str>) -> Vec<LinkedOrg> {
    let mut found: Vec<LinkedOrg> = Vec::new();
    for org in orgs.into_iter().flatten() {
        if found.iter().all(|o| o.id != org.id) {
            found.push(org.clone());
        }
    }
    found.sort_by_cached_key(|o| (Some(o.id.as_str()) != first, folded(&o.name), o.name.clone()));
    found
}

/// A name with its case and accents off, so "Émile" sits among the Es as
/// `localeCompare` has it.
fn folded(name: &str) -> String {
    let accent = |c: &char| ('\u{300}'..='\u{36f}').contains(c);
    let plain = DecomposingNormalizerBorrowed::new_nfd().normalize(name);
    plain.chars().filter(|c| !accent(c)).collect::<String>().to_lowercase()
}

/// The page's cards: one per org in `orgs`' order, then "No organization". An
/// org no item is in draws no card, so a filter to it is an empty page.
pub fn group_by_org<T>(
    items: Vec<T>,
    org_of: impl Fn(&T) -> Option<LinkedOrg>,
    orgs: &[LinkedOrg],
) -> Vec<OrgGroup<T>> {
    let card = |org| OrgGroup { org, items: Vec::new() };
    let mut groups: Vec<OrgGroup<T>> = orgs.iter().cloned().map(Some).map(card).collect();
    groups.push(card(None));
    for item in items {
        let org = org_of(&item).map(|o| o.id);
        let at = groups
            .iter()
            .position(|g| g.org.as_ref().map(|o| &o.id) == org.as_ref());
        let at = at.unwrap_or(groups.len() - 1);
        groups[at].items.push(item);
    }
    groups.retain(|g| !g.items.is_empty());
    groups
}

/// The org filter's value.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum OrgFilter {
    #[default]
    All,
    /// The servers linked to none.
    Unlinked,
    /// One org, by id.
    Org(String),
}

impl OrgFilter {
    pub fn shows<T>(&self, group: &OrgGroup<T>) -> bool {
        match self {
            OrgFilter::All => true,
            OrgFilter::Unlinked => group.org.is_none(),
            OrgFilter::Org(id) => group.org.as_ref().is_some_and(|o| o.id == *id),
        }
    }
}

const MASK: &str = "••••";

/// An address with its host cut to four characters, since Settings gets
/// screenshotted: enough to tell two servers apart, not enough to reach one.
pub fn mask_address(address: &str) -> String {
    // An SSH line may carry flags (`-p 2222`); the destination is what names it.
    let line = address.trim();
    let line = match line.strip_prefix("ssh") {
        Some(rest) if rest.starts_with(char::is_whitespace) => rest,
        _ => line,
    };
    let words: Vec<&str> = line.split_whitespace().collect();
    let named = words.iter().find(|w| w.contains('@')).or(words.last());
    let text = named.copied().unwrap_or_default();
    let scheme = match text.find("://") {
        Some(at) if at > 0 && text[..at].bytes().all(|b| b.is_ascii_alphabetic()) => &text[..at + 3],
        _ => "",
    };
    let rest = &text[scheme.len()..];
    let (user, host) = rest.split_at(rest.rfind('@').map_or(0, |at| at + 1));
    let host = host.split('/').next().unwrap_or_default();
    format!("{scheme}{user}{}{MASK}", host.chars().take(4).collect::<String>())
}

/// How Dray reaches a server, said in a word: through an SSH login, Dray's
/// relay, or an address the reader pasted.
pub fn route_of(server: &ServerInfo) -> &'static str {
    let filled = |line: &Option<String>| line.as_ref().is_some_and(|l| !l.is_empty());
    let host = host_of(&server.url);
    if server.kind == ServerKind::Boat {
        "Boat sandbox"
    } else if filled(&server.ssh) {
        "SSH"
    } else if host.starts_with("relay.") || host.contains(".relay.") {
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

fn host_of(address: &str) -> String {
    let host = url::Url::parse(address)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string));
    host.unwrap_or_default()
}

/// A server's line under its name: how it connects, and where to, masked.
pub fn connects_via(server: &ServerInfo) -> String {
    let route = route_of(server);
    let address = server.ssh.as_deref().unwrap_or(&server.url);
    if server.kind == ServerKind::Boat || address.is_empty() {
        return route.into();
    }
    format!("{route} · {}", mask_address(address))
}

/// Why a server is not connected, as its row says it: a refused or unanswered
/// connect is "Not reachable", and any address left inside the server's own
/// words is masked like the line beside it.
pub fn reason_of(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    if lower.starts_with("could not reach ") {
        return "Not reachable".into();
    }
    let mut said = String::new();
    let mut at = 0;
    while let Some(found) = next_address(&lower, at) {
        let end = error[found..]
            .find(char::is_whitespace)
            .map_or(error.len(), |n| found + n);
        said += &error[at..found];
        said += &mask_address(&error[found..end]);
        at = end;
    }
    said + &error[at..]
}

/// Where the next `ws://host` or `wss://host` starts, at a word's edge.
fn next_address(text: &str, from: usize) -> Option<usize> {
    let mut at = from;
    loop {
        let found = at + text[at..].find("ws")?;
        let edge = !text[..found].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let rest = &text[found + 2..];
        let host = rest.strip_prefix('s').unwrap_or(rest).strip_prefix("://");
        if edge && host.is_some_and(|h| !h.starts_with([':', '/']) && h.starts_with(|c: char| !c.is_whitespace())) {
            return Some(found);
        }
        at = found + 2;
    }
}

/// Tailwind's blue-500, orange-500, emerald-600, violet-500, pink-500 and
/// cyan-600, as `oklch` takes them: lightness, chroma, hue.
const BADGES: [(f32, f32, f32); 6] = [
    (0.623, 0.214, 259.815),
    (0.705, 0.213, 47.604),
    (0.596, 0.145, 163.225),
    (0.606, 0.25, 292.717),
    (0.656, 0.241, 354.308),
    (0.609, 0.126, 221.723),
];

/// The badge's colour, under white, kept per org across launches by hashing its
/// id rather than by its place in the list, which moves as orgs come and go.
pub fn badge_of(org: &LinkedOrg) -> (f32, f32, f32) {
    // `for (const c of id)` walks characters, and `charCodeAt(0)` is each one's first unit.
    let unit = |c: char| i32::from(c.encode_utf16(&mut [0; 2])[0]);
    let chars = org.id.chars();
    let hash = chars.fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(unit(c)));
    BADGES[hash.unsigned_abs() as usize % BADGES.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::server;
    use serde_json::json;

    fn org(id: &str, name: &str) -> LinkedOrg {
        LinkedOrg {
            id: id.into(),
            name: name.into(),
            slug: name.to_lowercase(),
        }
    }

    /// React's `badgeOf`, run over the same ids.
    #[test]
    fn an_org_has_the_colour_the_other_clients_give_it() {
        let seeds = [
            ("a", 1),
            ("org_monorepo", 2),
            ("org_acme", 1),
            ("01a2a68c-c95f-73a2-beb9-582b1f2e09cf", 5),
            ("Ünïcode 🙂", 5),
            ("", 0),
        ];
        for (id, badge) in seeds {
            assert_eq!(badge_of(&org(id, "x")), BADGES[badge], "{id}");
        }
    }

    fn three() -> [LinkedOrg; 3] {
        [org("o1", "Personal"), org("o2", "Acme Labs"), org("o3", "Zed")]
    }

    fn names(orgs: &[LinkedOrg]) -> Vec<&str> {
        orgs.iter().map(|o| o.name.as_str()).collect()
    }

    #[test]
    fn puts_this_macs_org_first_the_rest_by_name_each_once() {
        let [personal, acme, zed] = three();
        let all = [Some(&zed), Some(&acme), None, Some(&personal), Some(&acme)];
        assert_eq!(names(&orgs_of(all, Some("o3"))), ["Zed", "Acme Labs", "Personal"]);
        assert_eq!(names(&orgs_of(all, None)), ["Acme Labs", "Personal", "Zed"]);
        let (emile, fjord) = (org("o4", "Émile"), org("o5", "fjord"));
        assert_eq!(
            names(&orgs_of([Some(&zed), Some(&emile), Some(&fjord)], None)),
            ["Émile", "fjord", "Zed"]
        );
    }

    fn cards() -> Vec<OrgGroup<(&'static str, Option<LinkedOrg>)>> {
        let [personal, acme, _] = three();
        let items = vec![
            ("mac", Some(personal.clone())),
            ("nas", None),
            ("sandbox", Some(acme)),
            ("vps", Some(personal)),
        ];
        let orgs = orgs_of(items.iter().map(|i| i.1.as_ref()), Some("o1"));
        group_by_org(items, |i| i.1.clone(), &orgs)
    }

    #[test]
    fn draws_a_card_per_org_then_no_organization_keeping_the_lists_order_inside_each() {
        let drawn: Vec<_> = cards()
            .iter()
            .map(|g| {
                (
                    g.org.as_ref().map(|o| o.name.clone()),
                    g.items.iter().map(|i| i.0).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            drawn,
            [
                (Some("Personal".into()), vec!["mac", "vps"]),
                (Some("Acme Labs".into()), vec!["sandbox"]),
                (None, vec!["nas"]),
            ]
        );
    }

    #[test]
    fn filters_to_one_org_or_to_the_unlinked() {
        let cards = cards();
        let shown = |filter: OrgFilter| -> Vec<Option<&str>> {
            let shown = cards.iter().filter(|g| filter.shows(g));
            shown.map(|g| g.org.as_ref().map(|o| o.name.as_str())).collect()
        };
        assert_eq!(shown(OrgFilter::Org("o2".into())), [Some("Acme Labs")]);
        assert_eq!(shown(OrgFilter::Unlinked), [None]);
        assert_eq!(shown(OrgFilter::All).len(), 3);
    }

    #[test]
    fn draws_no_card_for_an_org_nothing_is_in() {
        let [personal, ..] = three();
        let cards = group_by_org(vec!["nas"], |_| None, &[personal]);
        assert_eq!(cards.iter().map(|g| g.org.clone()).collect::<Vec<_>>(), [None]);
    }

    #[test]
    fn masks_all_but_the_scheme_the_user_and_four_characters_of_the_host() {
        for (address, said) in [
            ("ssh root@203.0.113.7", "root@203.••••"),
            ("ssh -p 2222 deploy@box.example.com", "deploy@box.••••"),
            ("wss://m7q2xk.relay.drayhq.com", "wss://m7q2••••"),
            ("ws://127.0.0.1:7317/", "ws://127.••••"),
            ("hetzner", "hetz••••"),
            ("sshbox", "sshb••••"),
        ] {
            assert_eq!(mask_address(address), said);
        }
    }

    #[test]
    fn matches_a_saved_address_to_its_own_relay_address_whatever_the_scheme() {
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
        assert_eq!(
            reason_of("news: ws://10.0.0.4:7317/x, wss:// and WSS://ABCDEF"),
            "news: ws://10.0•••• wss:// and WSS://ABCD••••"
        );
    }

    #[test]
    fn says_the_route_and_the_masked_address_and_never_the_whole_of_it() {
        for (more, said) in [
            (
                json!({ "ssh": "ssh root@203.0.113.7", "url": "" }),
                "SSH · root@203.••••",
            ),
            (
                json!({ "url": "wss://m7q2xk.relay.drayhq.com", "kind": "mac" }),
                "Relay · wss://m7q2••••",
            ),
            (json!({ "url": "ws://10.0.0.4:7317" }), "Address · ws://10.0••••"),
            (
                json!({ "ssh": "ssh dray-sandbox", "url": "", "kind": "boat" }),
                "Boat sandbox",
            ),
            (json!({ "url": "" }), "Address"),
        ] {
            assert_eq!(connects_via(&server("s", more)), said);
        }
    }

    #[test]
    fn an_orgs_badge_keeps_its_colour() {
        let [personal, acme, _] = three();
        // What React's hash gives these ids: 3490 and 3491.
        assert_eq!(badge_of(&personal), BADGES[3490 % 6]);
        assert_eq!(badge_of(&acme), BADGES[3491 % 6]);
    }
}
