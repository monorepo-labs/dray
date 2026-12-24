//! The plugin marketplace as the trackers read it: `lib/pluginMarket.ts`, and
//! which trackers there are left to add, `lib/trackerOffers.ts`.
//!
//! The first half is a stand-in for the `plugin-market` job's file, which a
//! part can't reach.

use std::time::Duration;

use dray_core::byo_boat::plugin::Maker;
use dray_core::issues::{IssueTracker, TrackerAccount};
use rune::Tx;
use serde::Deserialize;
use ui_base::{App, Reply, error_text, json};
use ui_issues::{IntegrationsView, TrackerPlugin, tracker_id, trackers_on_issues};

use crate::{Done, after};

/// One plugin in the marketplace, `PluginListing`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Listing {
    pub name: String,
    pub kind: String,
    pub title: String,
    pub author: String,
    pub repo: String,
    pub commit: String,
    pub path: Option<String>,
    pub icon: Option<String>,
    pub installs: Option<u64>,
}

#[derive(Default)]
pub struct Market {
    pub listings: Option<Vec<Listing>>,
    /// The read that is out, so one lost to a reconnect can be given up on.
    reading: Option<u32>,
    reads: u32,
}

const READ_TIMEOUT: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_secs(5);

/// Reads the listing, unless a read is out. A failure keeps what was shown.
fn load(app: &mut App) {
    let market = app.part_mut::<Market>();
    if market.reading.is_some() {
        return;
    }
    market.reads += 1;
    let mine = market.reads;
    market.reading = Some(mine);
    app.call("plugin_listings", json!({ "fresh": false }), move |app, reply, _| {
        let market = app.part_mut::<Market>();
        if market.reading != Some(mine) {
            return;
        }
        market.reading = None;
        match reply {
            Ok(list) => match serde_json::from_value(list) {
                Ok(list) => {
                    market.listings = Some(list);
                    crate::mark::load(app);
                }
                Err(e) => log::warn!("plugin_listings: {e}"),
            },
            Err(e) => log::warn!("plugin_listings: {}", error_text(&e)),
        }
    });
    after(app, READ_TIMEOUT, move |app, _| {
        let market = app.part_mut::<Market>();
        if market.reading == Some(mine) {
            market.reading = None;
        }
    });
}

/// Asks until a read lands, while `wanted` still holds: a first one can fail
/// while the server is still starting.
pub fn want(app: &mut App, wanted: impl Fn(&App) -> bool + Send + 'static) {
    if app.part_mut::<Market>().listings.is_some() || !wanted(app) {
        return;
    }
    load(app);
    after(app, RETRY, move |app, _| want(app, wanted));
}

fn added(reply: Reply) -> Option<String> {
    reply.err().map(|e| error_text(&e))
}

/// Installs the listing at the commit the reader was shown: the server refuses
/// if the listing moved since. `done` runs once what is installed was read again.
pub fn install(app: &mut App, listing: &Listing, done: Done) {
    let source = format!("{}@{}", listing.name, listing.commit);
    app.call("plugin_add", json!({ "source": source }), move |app, reply, tx| {
        let why = added(reply);
        if why.is_some() {
            return done(app, why, tx);
        }
        ui_issues::trackers_moved(app, move |app, tx| done(app, None, tx));
    });
}

pub fn remove(app: &mut App, id: &str, done: Done) {
    app.call("plugin_remove", json!({ "id": id }), move |app, reply, tx| {
        let why = added(reply);
        if why.is_none() {
            ui_issues::trackers_moved(app, |_, _| {});
        }
        done(app, why, tx);
    });
}

/// "12", "1.2K"; `None` for none, so a new plugin never shows a 0. As
/// `Intl.NumberFormat("en", { notation: "compact" })` writes it.
pub fn install_count(n: Option<u64>) -> Option<String> {
    let n = n.filter(|n| *n > 0)?;
    let mut value = n as f64;
    for unit in ["", "K", "M", "B"] {
        // One decimal under 10, none past it, and 999.5 is the next unit's 1.
        let shown = match value {
            v if v < 9.95 && !unit.is_empty() => (v * 10.0).round() / 10.0,
            v => v.round(),
        };
        if shown < 1000.0 || unit == "B" {
            return Some(format!("{shown}{unit}"));
        }
        value /= 1000.0;
    }
    None
}

/// Where a listing's code is, at the commit Dray installs.
pub fn listing_source(l: &Listing) -> String {
    let at = format!("https://github.com/{}/tree/{}", l.repo, l.commit);
    match l.path.as_deref() {
        Some(path) if !path.is_empty() => format!("{at}/{path}"),
        _ => at,
    }
}

/// A tracker the reader can still put on the Issues page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offer {
    pub id: String,
    pub name: String,
    /// Signed in through its own CLI already, so there is nothing to fill in.
    pub signed_in: Option<String>,
    /// Whether it is signed in is still being asked.
    pub reading: bool,
    pub plugin: Option<TrackerPlugin>,
    pub listing: Option<Listing>,
}

/// Who made a plugin: its own install says for one here, its listing for the rest.
pub fn plugin_maker(plugin: Option<&TrackerPlugin>, listing: Option<&Listing>) -> Option<Maker> {
    match plugin {
        Some(plugin) => plugin.maker.clone(),
        None => listing.map(|l| Maker {
            author: l.author.clone(),
            source: Some(listing_source(l)),
        }),
    }
}

/// What is left to add: the built-in ones, then plugins, those installed here
/// before the rest of the marketplace in its own order.
pub fn offers(view: Option<&IntegrationsView>, listings: &[Listing]) -> (Vec<Offer>, Vec<Offer>) {
    let on: Vec<_> = trackers_on_issues(view)
        .into_iter()
        .filter(|t| t.account.is_some() || t.reading)
        .map(|t| tracker_id(t.id))
        .collect();
    let login = |a: Option<&TrackerAccount>| a.map(|a| a.user_id.clone());
    let built_in = |id, name: &str, signed_in, reading| Offer {
        id: tracker_id(id).into(),
        name: name.into(),
        signed_in,
        reading,
        ..Offer::default()
    };
    let mut first = vec![
        built_in(
            IssueTracker::Github,
            "GitHub",
            login(view.and_then(|v| v.github.as_ref())),
            false,
        ),
        built_in(IssueTracker::Linear, "Linear", None, false),
        built_in(
            IssueTracker::Gitlab,
            "GitLab",
            login(view.and_then(|v| v.gitlab.as_ref()?.as_ref())),
            view.is_some_and(|v| v.gitlab_reading),
        ),
    ];
    let listed = || listings.iter().filter(|l| l.kind == "issues");
    let installed = view.map_or(&[][..], |v| &v.plugins);
    let mut plugins: Vec<_> = installed
        .iter()
        .map(|p| Offer {
            id: p.id.clone(),
            name: p.name.clone(),
            plugin: Some(p.clone()),
            listing: listed().find(|l| l.name == p.id).cloned(),
            ..Offer::default()
        })
        .collect();
    let rest = listed().filter(|l| !installed.iter().any(|p| p.id == l.name));
    plugins.extend(rest.map(|l| Offer {
        id: l.name.clone(),
        name: l.title.clone(),
        listing: Some(l.clone()),
        ..Offer::default()
    }));
    let left = |o: &Offer| !on.contains(&o.id.as_str());
    first.retain(left);
    plugins.retain(left);
    (first, plugins)
}

/// The listing of the tracker plugin `id`.
pub fn listing<'a>(app: &'a App, id: &str) -> Option<&'a Listing> {
    let all = app.part::<Market>()?.listings.as_ref()?;
    all.iter().find(|l| l.kind == "issues" && l.name == id)
}

/// A press on a link that leaves the app.
pub fn open_url(tx: &mut Tx, url: &str) {
    // Redacted: a plugin's link can carry what was typed into its form.
    if let Err(e) = tx.open_url_redacted(url) {
        log::warn!("could not open a plugin's link: {e:?}");
    }
}
