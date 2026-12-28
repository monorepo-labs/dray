//! What a channel offers: `stable.json` or `beta.json`, as Tauri's updater
//! reads them.

use std::collections::BTreeMap;
use std::time::Duration;

use semver::Version;
use serde::Deserialize;
use ui_base::dray_core;
use ui_updates::updater::Channel;

const FEEDS: &str = "https://monorepo-labs.github.io/dray";

#[derive(Clone, Debug, Deserialize)]
pub struct Feed {
    pub version: Version,
    pub notes: Option<String>,
    pub platforms: BTreeMap<String, File>,
}

/// One system's file, and the signature over it.
#[derive(Clone, Debug, Deserialize)]
pub struct File {
    pub url: String,
    pub signature: String,
}

/// Where the feeds are. A debug build may read them elsewhere, as the core's
/// own check for servers may (`releases.rs`).
pub fn base() -> String {
    let elsewhere = std::env::var("DRAY_RELEASE_MANIFESTS").ok();
    elsewhere.filter(|_| cfg!(debug_assertions)).unwrap_or(FEEDS.into())
}

pub async fn read(base: &str, channel: Channel) -> Result<Feed, String> {
    let url = format!("{}/{}.json", base.trim_end_matches('/'), channel.id());
    let asked = dray_core::http().get(url).timeout(Duration::from_secs(30)).send();
    let answer = asked.await.and_then(|r| r.error_for_status());
    answer.map_err(said)?.json().await.map_err(said)
}

/// An error of the network's, with the cause under it that says what went wrong.
pub fn said(error: impl std::error::Error) -> String {
    let mut text = error.to_string();
    let mut under = error.source();
    while let Some(cause) = under {
        text = format!("{text}: {cause}");
        under = cause.source();
    }
    text
}

/// Whether `out` is for a reader on `channel`, over what runs and what is
/// already fetched. Newer, as ever, but for one case: a stable release is for
/// whoever left Beta, though every beta of this app sorts above it.
pub fn wanted(out: &Version, running: &Version, pending: Option<&Version>, channel: Channel) -> bool {
    let left_beta = channel == Channel::Stable && !running.pre.is_empty() && out.pre.is_empty();
    (left_beta || out > running) && pending.is_none_or(|have| out > have)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_wanted(out: &str, running: &str, pending: Option<&str>, channel: Channel) -> bool {
        let v = |s: &str| Version::parse(s).unwrap();
        wanted(&v(out), &v(running), pending.map(v).as_ref(), channel)
    }

    #[test]
    fn beta_takes_what_is_newer_than_all_it_has() {
        let on = |out, pending| is_wanted(out, "1.0.0-beta.2", pending, Channel::Beta);
        assert!(on("1.0.0-beta.3", None));
        assert!(on("1.0.0-beta.10", Some("1.0.0-beta.9")), "by number, not by letter");
        assert!(!on("1.0.0-beta.3", Some("1.0.0-beta.3")));
        assert!(!on("1.0.0-beta.2", None));
        assert!(!on("0.52.1", None), "a stable fix takes nobody off Beta");
        assert!(on("1.0.0", None));
    }

    #[test]
    fn leaving_beta_goes_back_to_the_stable_app() {
        let left = |out, pending| is_wanted(out, "1.0.0-beta.2", pending, Channel::Stable);
        assert!(left("0.52.1", None));
        assert!(!left("0.52.1", Some("0.52.1")));
        assert!(left("0.52.2", Some("0.52.1")));
        assert!(!left("0.53.0-beta.1", None));
    }

    #[test]
    fn a_stable_build_never_goes_back() {
        assert!(!is_wanted("0.52.1", "1.0.0", None, Channel::Stable));
        assert!(is_wanted("1.0.1", "1.0.0", None, Channel::Stable));
    }

    /// 1.0.0 is on Beta first, and the same one on Stable days later.
    #[test]
    fn a_stable_build_that_was_on_beta_first() {
        for channel in [Channel::Beta, Channel::Stable] {
            assert!(is_wanted("1.0.0", "1.0.0-beta.3", None, channel));
            assert!(!is_wanted("1.0.0", "1.0.0", None, channel), "the same, now on Stable");
            assert!(!is_wanted("0.52.3", "1.0.0", None, channel), "still or again on Stable");
        }
    }
}
