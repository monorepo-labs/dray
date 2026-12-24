//! What drayhq.com's `changelog.json` says, and what of it to announce
//! (`lib/changelog.ts`).

use std::cmp::Ordering;
use std::sync::{Arc, LazyLock};

use rune::Tx;
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::App;

use crate::host::host;
use crate::updater::{self, Channel};

/// The release this build is, which the React app reads from the same file.
pub static APP_VERSION: LazyLock<String> = LazyLock::new(|| {
    let conf: Value = serde_json::from_str(include_str!("../../../../desktop/src-tauri/tauri.conf.json"))
        .expect("tauri.conf.json is JSON");
    conf["version"]
        .as_str()
        .expect("tauri.conf.json names a version")
        .into()
});

/// The newest release the reader has been told about, or skipped past.
const SEEN: &str = "ade.changelogSeen";
const URL: &str = "https://www.drayhq.com/changelog.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Video,
    #[default]
    #[serde(other)]
    Image,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Media {
    pub kind: MediaKind,
    pub url: String,
    pub alt: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HighlightAction {
    pub label: String,
    pub target: String,
}

/// Whether the reader must act on a highlight. A condition's name makes it so
/// only where [`settle`] finds the condition holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Required {
    Flag(bool),
    When(String),
}

impl Default for Required {
    fn default() -> Self {
        Required::Flag(false)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ItemHighlight {
    pub apps: Vec<String>,
    pub action: Option<HighlightAction>,
    pub required: Required,
    /// The plain title, and picture, shown where a conditional `required` does not hold.
    pub otherwise: Option<String>,
    pub otherwise_media: Option<Media>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Item {
    pub title: Option<String>,
    pub body: String,
    pub media: Vec<Media>,
    pub highlight: Option<ItemHighlight>,
}

impl Item {
    /// The title, or the whole line for an item with none, marks dropped.
    pub fn heading(&self) -> String {
        crate::marks::plain(self.title.as_deref().unwrap_or(&self.body))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Section {
    /// `new`, `improved` or `fixed`.
    pub kind: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Release {
    pub version: String,
    pub date: Option<String>,
    pub notify: bool,
    pub beta: bool,
    pub sections: Vec<Section>,
}

/// One card of What's New, with the release it shipped in.
#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    pub version: String,
    pub item: Item,
}

impl Highlight {
    pub fn required(&self) -> bool {
        let h = self.item.highlight.as_ref();
        h.is_some_and(|h| !matches!(h.required, Required::Flag(false)))
    }

    pub fn action(&self) -> Option<&HighlightAction> {
        self.item.highlight.as_ref()?.action.as_ref()
    }
}

/// What [`settle`] reads a condition off, asked of this machine's server.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReaderFacts {
    pub remote_access: bool,
}

/// Semver order, prerelease below its release (`0.27.0-beta.1` < `0.27.0`).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let split = |v: &str| {
        let (core, pre) = v.split_once('-').unwrap_or((v, ""));
        let mut parts = core.split('.').map(|n| n.parse::<u64>().unwrap_or(0));
        let core = [(); 3].map(|()| parts.next().unwrap_or(0));
        (core, pre.to_string())
    };
    let ((a, ap), (b, bp)) = (split(a), split(b));
    a.cmp(&b).then_with(|| match (ap.is_empty(), bp.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => numeric(&ap).cmp(&numeric(&bp)),
    })
}

/// A prerelease's runs of digits as numbers, so `beta.10` follows `beta.2`.
fn numeric(pre: &str) -> Vec<(u64, String)> {
    pre.split('.')
        .map(|part| match part.parse() {
            Ok(n) => (n, String::new()),
            Err(_) => (0, part.into()),
        })
        .collect()
}

/// Betas belong to the beta channel alone.
pub fn for_channel(releases: &[Release], channel: Channel) -> Vec<Release> {
    let kept = releases.iter().filter(|r| channel == Channel::Beta || !r.beta);
    kept.cloned().collect()
}

/// The release's items flagged as highlights for this app, in file order.
pub fn desktop_highlights(release: &Release) -> Vec<Highlight> {
    let items = release.sections.iter().flat_map(|s| &s.items);
    items
        .filter(|i| {
            let apps = i.highlight.as_ref().map(|h| h.apps.as_slice()).unwrap_or_default();
            apps.iter().any(|a| a == "desktop")
        })
        .map(|item| Highlight {
            version: release.version.clone(),
            item: item.clone(),
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Next {
    pub release: Option<Release>,
    pub highlights: Vec<Highlight>,
    pub seen: Option<String>,
}

/// What to announce, and the version to record as seen.
///
/// Highlights win: every desktop one from a release past `seen`, newest release
/// first, so one shipped in a release the reader updated straight past still
/// gets its card. With none, the newest `notify` release past `seen` gets the
/// small card.
///
/// Only a release the reader is already running counts. `seen` is `None` for an
/// install from before this feature, which hears of the newest release alone.
pub fn announcement(releases: &[Release], running: &str, seen: Option<&str>, facts: ReaderFacts) -> Next {
    let mut runnable: Vec<_> = releases
        .iter()
        .filter(|r| compare_versions(&r.version, running).is_le())
        .collect();
    runnable.sort_by(|a, b| compare_versions(&b.version, &a.version));
    let Some(newest) = runnable.first().map(|r| r.version.clone()) else {
        return Next {
            seen: seen.map(str::to_string),
            ..Next::default()
        };
    };
    let since = seen.unwrap_or("0.0.0");
    runnable.retain(|r| compare_versions(&r.version, since).is_gt());
    let release = runnable.iter().find(|r| r.notify).map(|r| (*r).clone());
    let told = if seen.is_some() { runnable.len() } else { 1 };
    let mut highlights: Vec<_> = runnable
        .iter()
        .take(told)
        .flat_map(|r| desktop_highlights(r))
        .map(|h| settle(h, facts))
        .collect();
    // Stable: required ones lead, each group keeping its newest-first order.
    highlights.sort_by_key(|h| !h.required());
    Next {
        release: release.filter(|_| highlights.is_empty()),
        highlights,
        seen: match seen {
            Some(seen) if compare_versions(seen, &newest).is_ge() => Some(seen.into()),
            _ => Some(newest),
        },
    }
}

/// A highlight whose `required` names a condition, decided for this reader: the
/// action card where it holds, else a plain card under its `otherwise` title
/// with no action. A condition this build does not know reads as not holding.
pub fn settle(mut h: Highlight, facts: ReaderFacts) -> Highlight {
    let Some(hl) = h.item.highlight.as_mut() else { return h };
    let Required::When(condition) = &hl.required else {
        return h;
    };
    let holds = condition == "remote-access" && facts.remote_access;
    hl.required = Required::Flag(holds);
    if !holds {
        hl.action = None;
        if let Some(media) = hl.otherwise_media.clone() {
            h.item.media = vec![media];
        }
        if let Some(title) = hl.otherwise.clone() {
            h.item.title = Some(title);
        }
    }
    h
}

/// Whether any desktop highlight waits on a condition, so the server is asked
/// only when an answer matters.
fn needs_facts(releases: &[Release]) -> bool {
    let conditional = |h: &Highlight| {
        matches!(
            h.item.highlight,
            Some(ItemHighlight {
                required: Required::When(_),
                ..
            })
        )
    };
    releases.iter().any(|r| desktop_highlights(r).iter().any(conditional))
}

type Landing = Box<dyn FnOnce(&mut App, Result<Arc<Vec<Release>>, String>, &mut Tx) + Send>;

#[derive(Default)]
struct Feed {
    held: Option<Arc<Vec<Release>>>,
    waiting: Vec<Landing>,
}

/// The whole feed, fetched once a run. A failure is forgotten, so the next
/// caller asks again.
pub fn fetch(
    app: &mut App,
    land: impl FnOnce(&mut App, Result<Arc<Vec<Release>>, String>, &mut Tx) + Send + 'static,
    tx: &mut Tx,
) {
    let feed = app.part_mut::<Feed>();
    if let Some(held) = feed.held.clone() {
        return land(app, Ok(held), tx);
    }
    feed.waiting.push(Box::new(land));
    if feed.waiting.len() > 1 {
        return;
    }
    host(app, "fetch_changelog", json!({}), download(), |app, reply, tx| {
        let read = reply
            .map_err(|e| ui_base::error_text(&e))
            .and_then(|feed| serde_json::from_value(feed).map_err(|e| e.to_string()))
            .map(Arc::new);
        let feed = app.part_mut::<Feed>();
        feed.held = read.clone().ok();
        for land in std::mem::take(&mut feed.waiting) {
            land(app, read.clone(), tx);
        }
    });
}

async fn download() -> ui_base::Reply {
    let url = cfg!(debug_assertions)
        .then(|| std::env::var("DRAY_CHANGELOG_URL").ok())
        .flatten();
    let read = async {
        let asked = dray_core::http().get(url.as_deref().unwrap_or(URL)).send().await?;
        asked.error_for_status()?.bytes().await
    };
    let body = read.await.map_err(|e| e.to_string())?;
    serde_json::from_slice(&body).map_err(|e| e.to_string().into())
}

/// What is worth telling the reader once, with the version to record when they
/// have dealt with it.
#[derive(Clone, Debug, PartialEq)]
pub enum Announcement {
    Card { release: Release, seen: String },
    Highlights { highlights: Vec<Highlight>, seen: String },
}

impl Announcement {
    pub fn seen(&self) -> &str {
        match self {
            Announcement::Card { seen, .. } | Announcement::Highlights { seen, .. } => seen,
        }
    }
}

/// Records this build's own version as seen on a machine Dray never ran on, so
/// a first launch announces nothing. At startup, not once the feed arrives: a
/// launch whose request fails would leave the next looking like an old install.
pub fn mark_fresh_install(app: &mut App) {
    if app.prefs.fresh() {
        mark_seen(app, &APP_VERSION);
    }
}

/// Recorded on dismissal rather than on showing, so a reader who quits without
/// touching the card gets it again next launch.
pub fn mark_seen(app: &mut App, version: &str) {
    app.prefs.set(SEEN, version);
}

/// Asks the feed and hands `land` what is worth announcing. With nothing to
/// show, that is recorded here and `land` never runs. Every failure is silence.
pub fn check(app: &mut App, land: impl FnOnce(&mut App, Announcement, &mut Tx) + Send + 'static, tx: &mut Tx) {
    fetch(
        app,
        |app, feed, tx| {
            let feed = match feed {
                Ok(feed) => for_channel(&feed, updater::channel(app)),
                Err(e) => return log::info!("changelog: {e}"),
            };
            if !needs_facts(&feed) {
                return announce(app, &feed, ReaderFacts::default(), land, tx);
            }
            app.call("get_remote_access", json!({}), move |app, reply, tx| {
                // Read as on where it can't be asked: telling someone to reconnect who
                // need not costs less than leaving them with a phone that can't.
                let remote_access = reply.map_or(true, |r| r["on"].as_bool().unwrap_or(false));
                announce(app, &feed, ReaderFacts { remote_access }, land, tx);
            });
        },
        tx,
    );
}

fn announce(
    app: &mut App,
    feed: &[Release],
    facts: ReaderFacts,
    land: impl FnOnce(&mut App, Announcement, &mut Tx),
    tx: &mut Tx,
) {
    let seen = app.prefs.str(SEEN).map(str::to_string);
    let next = announcement(feed, &APP_VERSION, seen.as_deref(), facts);
    match (next.seen, next.release) {
        (Some(seen), _) if !next.highlights.is_empty() => {
            let highlights = next.highlights;
            land(app, Announcement::Highlights { highlights, seen }, tx);
        }
        (Some(seen), Some(release)) => land(app, Announcement::Card { release, seen }, tx),
        (Some(now), None) if Some(&now) != seen.as_ref() => mark_seen(app, &now),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(version: &str, notify: bool) -> Release {
        Release {
            version: version.into(),
            notify,
            beta: version.contains('-'),
            ..Release::default()
        }
    }

    fn feed() -> Vec<Release> {
        vec![
            rel("0.29.0", true),
            rel("0.28.0", true),
            rel("0.27.0", false),
            rel("0.26.0", true),
        ]
    }

    fn next(feed: &[Release], running: &str, seen: Option<&str>) -> Next {
        announcement(feed, running, seen, ReaderFacts::default())
    }

    fn version(next: &Next) -> Option<&str> {
        next.release.as_ref().map(|r| r.version.as_str())
    }

    #[test]
    fn orders_by_number_prerelease_below_its_release() {
        assert!(compare_versions("0.27.0", "0.26.9").is_gt());
        assert!(compare_versions("0.10.0", "0.9.0").is_gt());
        assert!(compare_versions("0.27.0-beta.1", "0.27.0").is_lt());
        assert!(compare_versions("0.27.0-beta.10", "0.27.0-beta.2").is_gt());
        assert!(compare_versions("0.27.0", "0.27.0").is_eq());
    }

    #[test]
    fn announces_the_newest_flagged_release_past_seen_that_is_running() {
        let next = next(&feed(), "0.28.0", Some("0.27.0"));
        assert_eq!(version(&next), Some("0.28.0"));
        assert_eq!(next.seen.as_deref(), Some("0.28.0"));
    }

    #[test]
    fn never_announces_a_release_ahead_of_the_build() {
        assert_eq!(version(&next(&feed(), "0.27.0", Some("0.27.0"))), None);
    }

    #[test]
    fn stays_quiet_once_seen() {
        assert_eq!(version(&next(&feed(), "0.28.0", Some("0.28.0"))), None);
    }

    #[test]
    fn a_fresh_install_seeded_with_its_own_version_has_seen_everything() {
        let next = next(&feed(), "0.28.0", Some("0.28.0"));
        assert_eq!(version(&next), None);
        assert_eq!(next.seen.as_deref(), Some("0.28.0"));
    }

    #[test]
    fn an_existing_install_meeting_the_feature_gets_the_newest_flagged_one() {
        assert_eq!(version(&next(&feed(), "0.28.0", None)), Some("0.28.0"));
    }

    #[test]
    fn an_unflagged_release_moves_seen_without_a_card() {
        let next = next(&feed(), "0.27.0", Some("0.26.0"));
        assert_eq!(version(&next), None);
        assert_eq!(next.seen.as_deref(), Some("0.27.0"));
    }

    #[test]
    fn hides_betas_off_the_beta_channel() {
        let feed = [rel("0.27.0-beta.1", false), rel("0.26.0", false)];
        let stable = for_channel(&feed, Channel::Stable);
        assert_eq!(
            stable.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(),
            ["0.26.0"]
        );
        assert_eq!(for_channel(&feed, Channel::Beta).len(), 2);
    }

    fn item(title: &str, apps: Option<&[&str]>) -> Item {
        Item {
            title: Some(title.into()),
            highlight: apps.map(|apps| ItemHighlight {
                apps: apps.iter().map(|a| a.to_string()).collect(),
                ..ItemHighlight::default()
            }),
            ..Item::default()
        }
    }

    fn with_items(version: &str, notify: bool, items: Vec<Item>) -> Release {
        let kind = "new".into();
        Release {
            sections: vec![Section { kind, items }],
            ..rel(version, notify)
        }
    }

    fn highlighted() -> Vec<Release> {
        vec![
            with_items(
                "0.30.0",
                false,
                vec![
                    item("Big", Some(&["desktop"])),
                    item("Phone", Some(&["ios"])),
                    item("Small", None),
                ],
            ),
            with_items("0.29.0", true, vec![item("Older", Some(&["desktop", "android"]))]),
            with_items("0.28.0", true, vec![item("Card only", None)]),
        ]
    }

    fn titles(next: &Next) -> Vec<&str> {
        next.highlights.iter().filter_map(|h| h.item.title.as_deref()).collect()
    }

    #[test]
    fn pages_every_desktop_highlight_past_seen_newest_release_first_and_no_card() {
        let next = next(&highlighted(), "0.30.0", Some("0.28.0"));
        assert_eq!(titles(&next), ["Big", "Older"]);
        assert_eq!(next.highlights[0].version, "0.30.0");
        assert_eq!(next.release, None);
        assert_eq!(next.seen.as_deref(), Some("0.30.0"));
    }

    #[test]
    fn a_release_with_no_desktop_highlights_keeps_the_card() {
        let next = next(&highlighted(), "0.28.0", Some("0.27.0"));
        assert_eq!(next.highlights, []);
        assert_eq!(version(&next), Some("0.28.0"));
    }

    #[test]
    fn an_install_from_before_the_feature_hears_of_the_newest_release_alone() {
        assert_eq!(titles(&next(&highlighted(), "0.30.0", None)), ["Big"]);
    }

    #[test]
    fn puts_a_required_highlight_first_from_whichever_release_it_came() {
        let mut must = item("Pair again", Some(&["desktop"]));
        must.highlight.as_mut().unwrap().required = Required::Flag(true);
        let mut feed = highlighted();
        feed[1] = with_items("0.29.0", true, vec![item("Older", Some(&["desktop"])), must]);
        let next = next(&feed, "0.30.0", Some("0.28.0"));
        assert_eq!(titles(&next), ["Pair again", "Big", "Older"]);
    }

    #[test]
    fn settles_a_conditional_highlight_by_the_readers_remote_access() {
        let relay: Item = serde_json::from_value(json!({
            "title": "Reconnect your phone and other Macs. Remote access is now more reliable and faster",
            "body": "",
            "media": [{ "kind": "image", "url": "link.png", "alt": "" }],
            "highlight": {
                "apps": ["desktop"],
                "action": { "label": "Open Servers settings", "target": "settings/servers" },
                "required": "remote-access",
                "otherwise": "Remote access is now more reliable and faster",
                "otherwiseMedia": { "kind": "image", "url": "path.png", "alt": "" },
            },
        }))
        .unwrap();
        let feed = [with_items("0.30.0", true, vec![item("Big", Some(&["desktop"])), relay])];
        let ask = |remote_access| announcement(&feed, "0.30.0", Some("0.29.0"), ReaderFacts { remote_access });

        let on = ask(true);
        assert!(titles(&on)[0].starts_with("Reconnect"));
        assert_eq!(titles(&on)[1], "Big");
        assert!(on.highlights[0].required());
        assert_eq!(on.highlights[0].action().unwrap().target, "settings/servers");
        assert_eq!(on.highlights[0].item.media[0].url, "link.png");

        let off = ask(false);
        assert_eq!(titles(&off), ["Big", "Remote access is now more reliable and faster"]);
        assert!(!off.highlights[1].required());
        assert_eq!(off.highlights[1].action(), None);
        assert_eq!(off.highlights[1].item.media[0].url, "path.png");
    }

    #[test]
    fn reads_a_condition_this_build_does_not_know_as_not_holding() {
        let mut x = item("X", Some(&["desktop"]));
        let hl = x.highlight.as_mut().unwrap();
        hl.required = Required::When("on-a-boat".into());
        hl.otherwise = Some("Y".into());
        let version = "0.30.0".into();
        let settled = settle(Highlight { version, item: x }, ReaderFacts { remote_access: true });
        assert_eq!(settled.item.title.as_deref(), Some("Y"));
        assert!(!settled.required());
    }

    #[test]
    fn reads_a_feed_built_before_highlights_existed() {
        let old: Release = serde_json::from_value(json!({
            "version": "0.30.0", "date": null, "notify": true, "beta": false,
            "sections": [{ "kind": "new", "items": [{ "title": "X", "body": "", "media": [] }] }],
        }))
        .unwrap();
        assert_eq!(desktop_highlights(&old), []);
        assert_eq!(version(&next(&[old], "0.30.0", Some("0.29.0"))), Some("0.30.0"));
    }

    fn checked(app: &mut App) -> Option<Announcement> {
        #[derive(Default)]
        struct Got(Option<Announcement>);
        let land = |app: &mut App, a, _: &mut Tx| app.part_mut::<Got>().0 = Some(a);
        check(app, land, &mut Tx::default());
        app.part_mut::<Got>().0.take()
    }

    #[test]
    fn a_check_with_nothing_to_show_records_what_it_read() {
        let mut app = App::bare();
        let quiet = json!([{ "version": "0.1.0", "sections": [] }]);
        app.answers(&[("fetch_changelog", quiet)]);
        assert_eq!(checked(&mut app), None);
        assert_eq!(app.prefs.str(SEEN), Some("0.1.0"));
    }

    #[test]
    fn a_server_that_cannot_be_asked_reads_as_remote_access_on() {
        let highlight = json!({ "apps": ["desktop"], "action": null, "required": "remote-access" });
        let feed = json!([{ "version": "0.1.0", "sections": [{ "kind": "new", "items": [
            { "title": "Pair again", "body": "", "media": [], "highlight": highlight },
        ] }] }]);
        let mut app = App::bare();
        app.answers(&[("fetch_changelog", feed)]);
        let Some(Announcement::Highlights { highlights, .. }) = checked(&mut app) else {
            panic!("nothing announced");
        };
        assert!(highlights[0].required());
        assert_eq!(app.prefs.str(SEEN), None, "only a dismissal marks it seen");
    }
}
