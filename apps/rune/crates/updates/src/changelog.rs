//! What drayhq.com's `changelog.json` says, and what of it to announce
//! (`lib/changelog.ts`).

use std::cmp::Ordering;
use std::sync::{Arc, LazyLock};

use dray_core::releases;
use rune::Tx;
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::App;

use crate::host::host;
use crate::updater::{self, Channel};

/// The release of today's app this build matches, whose changelog the two share.
/// Not [`ui_base::VERSION`], which is this app's own.
pub static APP_VERSION: LazyLock<String> = LazyLock::new(|| {
    let conf: Value = serde_json::from_str(include_str!("../../../../desktop/src-tauri/tauri.conf.json"))
        .expect("tauri.conf.json is JSON");
    conf["version"]
        .as_str()
        .expect("tauri.conf.json names a version")
        .into()
});

/// The newest of today's app's releases the reader has been told about, or
/// skipped past. That app reads the same key, so nothing of this one's goes in it.
const SEEN: &str = "ade.changelogSeen";
/// The same, of this app's own releases.
const OWN_SEEN: &str = "ade.changelogSeenOwn";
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
struct Next {
    pub release: Option<Release>,
    pub highlights: Vec<Highlight>,
    pub seen: Option<String>,
}

/// The newest release told of, or skipped past, in each of the changelog's two
/// lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// Today's app's.
    pub today: Option<String>,
    /// This app's.
    pub own: Option<String>,
}

/// What to announce from both lines, and the marks once the reader has dealt
/// with it.
#[derive(Clone, Debug, Default, PartialEq)]
struct News {
    release: Option<Release>,
    highlights: Vec<Highlight>,
    seen: Seen,
}

/// A version as the updater sorts it: 0.53.0 comes after 1.0.0-beta.N.
fn placed(version: &str) -> Option<semver::Version> {
    semver::Version::parse(version).ok().map(|v| releases::place(&v))
}

fn compare_versions(a: &str, b: &str) -> Ordering {
    placed(a).cmp(&placed(b))
}

/// Whether a release is this app's own. Today's app ends below 0.53.0.
fn is_own(release: &Release) -> bool {
    placed(&release.version).is_some_and(|v| !releases::is_tauri(&v))
}

/// What to announce from both lines, each by its own version and its own mark.
///
/// As one line, this app's would sit above every one of the other's: what is out
/// of today's app and not yet in this build would be announced, and once this
/// app's own release was seen, nothing of the other's would be again.
fn announcement(releases: &[Release], running: [&str; 2], seen: &Seen, facts: ReaderFacts) -> News {
    let (own, today): (Vec<_>, Vec<_>) = releases.iter().cloned().partition(is_own);
    let [ours, theirs] = running;
    let mut own = next_in(&own, ours, seen.own.as_deref(), facts);
    let mut today = next_in(&today, theirs, seen.today.as_deref(), facts);

    let mut news = News {
        seen: seen.clone(),
        ..News::default()
    };
    news.highlights.append(&mut own.highlights);
    news.highlights.append(&mut today.highlights);
    news.highlights.sort_by_key(|h| !h.required());
    // One card at a time. A line whose card has to wait keeps its mark, so the
    // next launch shows it.
    for (line, mark) in [(own, &mut news.seen.own), (today, &mut news.seen.today)] {
        if line.release.is_none() || (news.highlights.is_empty() && news.release.is_none()) {
            *mark = line.seen;
            news.release = news.release.or(line.release);
        }
    }
    news
}

/// What to announce from one line, and the version to record as seen.
///
/// Highlights win: every desktop one from a release past `seen`, newest release
/// first, so one shipped in a release the reader updated straight past still
/// gets its card. With none, the newest `notify` release past `seen` gets the
/// small card.
///
/// Only a release the reader is already running counts. `seen` is `None` for an
/// install with no mark of this line yet, which hears of one release alone: the
/// newest with a desktop highlight or `notify`, past any quiet one above it.
/// React stops at the newest, where a quiet patch hides what it patches.
fn next_in(releases: &[Release], running: &str, seen: Option<&str>, facts: ReaderFacts) -> Next {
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
    if seen.is_none() {
        let tells = |r: &&Release| r.notify || !desktop_highlights(r).is_empty();
        runnable = runnable.into_iter().find(tells).into_iter().collect();
    }
    let release = runnable.iter().find(|r| r.notify).map(|r| (*r).clone());
    let mut highlights: Vec<_> = runnable
        .iter()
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
    Card { release: Release, seen: Seen },
    Highlights { highlights: Vec<Highlight>, seen: Seen },
}

impl Announcement {
    pub fn seen(&self) -> &Seen {
        match self {
            Announcement::Card { seen, .. } | Announcement::Highlights { seen, .. } => seen,
        }
    }
}

/// Records this build's own versions as seen on a machine Dray never ran on, so
/// a first launch announces nothing. At startup, not once the feed arrives: a
/// launch whose request fails would leave the next looking like an old install.
pub fn mark_fresh_install(app: &mut App) {
    if app.prefs.fresh() {
        let seen = Seen {
            today: Some(APP_VERSION.clone()),
            own: Some(ui_base::VERSION.into()),
        };
        mark_seen(app, &seen);
    }
}

/// Recorded on dismissal rather than on showing, so a reader who quits without
/// touching the card gets it again next launch.
pub fn mark_seen(app: &mut App, seen: &Seen) {
    for (key, version) in [(SEEN, &seen.today), (OWN_SEEN, &seen.own)] {
        if let Some(version) = version
            && app.prefs.str(key) != Some(version)
        {
            app.prefs.set(key, version.as_str());
        }
    }
}

/// Asks the feed and hands `land` what is worth announcing. With nothing to
/// show, that is recorded here and `land` never runs. Every failure is silence.
///
/// So is a run that shows onboarding: the next launch announces it, since only a
/// dismissal marks it seen. Known once every part has started up, so it is asked
/// as the feed lands.
pub fn check(app: &mut App, land: impl FnOnce(&mut App, Announcement, &mut Tx) + Send + 'static, tx: &mut Tx) {
    fetch(
        app,
        |app, feed, tx| {
            if ui_base::onboarding::this_run(app) {
                return;
            }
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
    let held = |key| app.prefs.str(key).map(str::to_string);
    let seen = Seen {
        today: held(SEEN),
        own: held(OWN_SEEN),
    };
    let News {
        release,
        highlights,
        seen,
    } = announcement(feed, [ui_base::VERSION, &APP_VERSION], &seen, facts);
    if !highlights.is_empty() {
        land(app, Announcement::Highlights { highlights, seen }, tx);
    } else if let Some(release) = release {
        land(app, Announcement::Card { release, seen }, tx);
    } else {
        mark_seen(app, &seen);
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
        next_in(feed, running, seen, ReaderFacts::default())
    }

    fn version(next: &Next) -> Option<&str> {
        next.release.as_ref().map(|r| r.version.as_str())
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

    /// 0.54.1 over 0.54.0's highlight and an older one's.
    fn patched(notify: bool) -> Vec<Release> {
        vec![
            rel("0.54.1", notify),
            with_items("0.54.0", true, vec![item("The Feed", Some(&["desktop"]))]),
            with_items("0.53.0", true, vec![item("Older", Some(&["desktop"]))]),
        ]
    }

    #[test]
    fn with_no_mark_a_quiet_patch_does_not_hide_the_highlights_below_it() {
        let next = next(&patched(false), "0.54.1", None);
        assert_eq!(titles(&next), ["The Feed"]);
        assert_eq!(next.release, None);
        assert_eq!(next.seen.as_deref(), Some("0.54.1"));
    }

    #[test]
    fn with_no_mark_a_patch_that_notifies_gets_its_own_card() {
        let next = next(&patched(true), "0.54.1", None);
        assert_eq!(next.highlights, []);
        assert_eq!(version(&next), Some("0.54.1"));
        assert_eq!(next.seen.as_deref(), Some("0.54.1"));
    }

    #[test]
    fn a_quiet_patch_over_a_release_already_seen_shows_nothing() {
        let next = next(&patched(false), "0.54.1", Some("0.54.0"));
        assert_eq!(next.highlights, []);
        assert_eq!(next.release, None);
        assert_eq!(next.seen.as_deref(), Some("0.54.1"));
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
        let ask = |remote_access| next_in(&feed, "0.30.0", Some("0.29.0"), ReaderFacts { remote_access });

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

    fn seen(today: &str, own: &str) -> Seen {
        let some = |v: &str| (!v.is_empty()).then(|| v.to_string());
        Seen {
            today: some(today),
            own: some(own),
        }
    }

    /// Of a build of `1.0.0-beta.2` made from today's `0.30.0`.
    fn both(feed: &[Release], was: &Seen) -> News {
        announcement(feed, ["1.0.0-beta.2", "0.30.0"], was, ReaderFacts::default())
    }

    /// The site's own order, by date, where a stable release may top a beta.
    fn two_lines() -> Vec<Release> {
        vec![
            rel("1.0.0-beta.3", true),
            rel("0.31.0", true),
            rel("1.0.0-beta.2", true),
            rel("0.30.0", true),
            rel("0.29.0", true),
        ]
    }

    fn card(news: &News) -> Option<&str> {
        news.release.as_ref().map(|r| r.version.as_str())
    }

    fn pages(news: &News) -> Vec<&str> {
        news.highlights.iter().filter_map(|h| h.item.title.as_deref()).collect()
    }

    fn must(title: &str) -> Item {
        let mut must = item(title, Some(&["desktop"]));
        must.highlight.as_mut().unwrap().required = Required::Flag(true);
        must
    }

    #[test]
    fn a_reader_who_updates_hears_of_this_apps_release_and_never_of_one_not_in_it() {
        let news = both(&two_lines(), &seen("0.30.0", ""));
        assert_eq!(card(&news), Some("1.0.0-beta.2"));
        assert_eq!(news.seen, seen("0.30.0", "1.0.0-beta.2"));
        let news = both(&two_lines(), &news.seen);
        assert_eq!(news.release, None);
        assert_eq!(news.seen, seen("0.30.0", "1.0.0-beta.2"));
    }

    #[test]
    fn a_card_in_each_line_takes_a_launch_each() {
        for was in [seen("0.29.0", "1.0.0-beta.1"), Seen::default()] {
            let first = both(&two_lines(), &was);
            assert_eq!(card(&first), Some("1.0.0-beta.2"), "{was:?}");
            assert_eq!(first.seen.today, was.today);
            let second = both(&two_lines(), &first.seen);
            assert_eq!(card(&second), Some("0.30.0"), "{was:?}");
            assert_eq!(both(&two_lines(), &second.seen).release, None);
        }
    }

    #[test]
    fn having_seen_this_apps_release_still_leaves_todays_highlights() {
        let mut feed = two_lines();
        feed[3] = with_items("0.30.0", true, vec![must("Pair again")]);
        let news = both(&feed, &seen("0.29.0", "1.0.0-beta.2"));
        assert_eq!(pages(&news), ["Pair again"]);
        assert_eq!(news.seen, seen("0.30.0", "1.0.0-beta.2"));
    }

    #[test]
    fn highlights_go_before_the_other_lines_card() {
        let mut feed = two_lines();
        feed[3] = with_items("0.30.0", true, vec![must("Pair again")]);
        let news = both(&feed, &seen("0.29.0", "1.0.0-beta.1"));
        assert_eq!(pages(&news), ["Pair again"]);
        assert_eq!(news.release, None);
        assert_eq!(news.seen, seen("0.30.0", "1.0.0-beta.1"));
        assert_eq!(card(&both(&feed, &news.seen)), Some("1.0.0-beta.2"));
    }

    #[test]
    fn pages_both_lines_together_with_what_must_be_done_first() {
        let mut feed = two_lines();
        feed[2] = with_items("1.0.0-beta.2", true, vec![item("Ours", Some(&["desktop"]))]);
        feed[3] = with_items(
            "0.30.0",
            true,
            vec![item("Theirs", Some(&["desktop"])), must("Pair again")],
        );
        let news = both(&feed, &seen("0.29.0", "1.0.0-beta.1"));
        assert_eq!(pages(&news), ["Pair again", "Ours", "Theirs"]);
        assert_eq!(news.seen, seen("0.30.0", "1.0.0-beta.2"));
    }

    /// Of a build of 0.53.0 made from today's 0.52.3.
    #[test]
    fn whoever_comes_to_0_53_0_hears_of_it_once() {
        let feed = [rel("0.53.0", true), rel("1.0.0-beta.4", true), rel("0.52.3", true)];
        let told = |was: &Seen| announcement(&feed, ["0.53.0", "0.52.3"], was, ReaderFacts::default());
        for own in ["", "1.0.0-beta.3", "1.0.0-beta.4"] {
            let news = told(&seen("0.52.3", own));
            assert_eq!(card(&news), Some("0.53.0"), "{own}");
            assert_eq!(news.seen, seen("0.52.3", "0.53.0"));
            assert_eq!(told(&news.seen).release, None);
        }
        let was = seen("0.52.3", "1.0.0-beta.4");
        let before = announcement(&feed, ["1.0.0-beta.4", "0.52.3"], &was, ReaderFacts::default());
        assert_eq!(before.release, None, "not yet in this build");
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
    fn this_apps_own_release_is_announced_and_marked_apart_from_todays() {
        let ours = json!({ "version": ui_base::VERSION, "notify": true, "beta": true, "sections": [] });
        let feed = json!([ours, { "version": "0.1.0", "notify": true, "sections": [] }]);
        let mut app = App::bare();
        app.prefs.set("ade.updateChannel", "beta");
        app.prefs.set(SEEN, "0.1.0");
        app.answers(&[("fetch_changelog", feed)]);
        let Some(Announcement::Card { release, seen }) = checked(&mut app) else {
            panic!("nothing announced");
        };
        assert_eq!(release.version, ui_base::VERSION);
        assert_eq!(app.prefs.str(OWN_SEEN), None, "only a dismissal marks it seen");
        mark_seen(&mut app, &seen);
        assert_eq!(app.prefs.str(OWN_SEEN), Some(ui_base::VERSION));
        assert_eq!(app.prefs.str(SEEN), Some("0.1.0"));
        assert_eq!(checked(&mut app), None);
    }

    #[test]
    fn a_run_that_onboards_announces_nothing_and_marks_nothing_seen() {
        let highlight = json!({ "apps": ["desktop"], "action": null, "required": false });
        let feed = json!([{ "version": "0.1.0", "sections": [{ "kind": "new", "items": [
            { "title": "Splits", "body": "", "media": [], "highlight": highlight },
        ] }] }]);
        let mut app = App::bare();
        app.answers(&[("fetch_changelog", feed)]);
        ui_base::onboarding::launch(&mut app, true);
        assert_eq!(checked(&mut app), None);
        assert_eq!(app.prefs.str(SEEN), None, "the next launch still announces it");
        ui_base::onboarding::launch(&mut app, false);
        assert!(checked(&mut app).is_some());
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
