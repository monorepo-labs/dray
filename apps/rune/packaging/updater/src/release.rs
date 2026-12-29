//! From a feed to a checked file on disk.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once, PoisonError};
use std::time::Duration;

use semver::Version;
use tokio::io::AsyncWriteExt;
use ui_base::{UpdateStatus, VERSION, dray_core};
use ui_updates::updater::Channel;

use crate::feed::{self, File, said, wanted};
use crate::install::Kind;
use crate::sign;

/// How long a download may say nothing. The whole of one has no limit: it is
/// some 100MB, on whatever connection the reader has.
const STALLED: Duration = Duration::from_secs(60);

/// Finds releases and holds the one fetched.
pub struct Updater {
    pub running: Version,
    pub kind: Kind,
    /// Waits on no download: only on another reader of it.
    pub pending: Mutex<Option<Pending>>,
    /// One check at a time, since two would write the same file. The window's own
    /// count of them starts over when it is reloaded, and a download does not.
    checking: tokio::sync::Mutex<()>,
    tidied: Once,
    feeds: String,
    key: String,
    /// Where a fetched release waits. It outlives the app, so a reader who quits
    /// without restarting is offered it at the next launch and fetches nothing.
    spool: PathBuf,
}

/// A release on disk, checked, for the reader to restart into.
#[derive(Clone, Debug)]
pub struct Pending {
    pub channel: Channel,
    pub version: Version,
    pub file: PathBuf,
    signature: String,
}

impl Updater {
    pub fn new(feeds: String, kind: Kind, spool: PathBuf) -> Updater {
        Updater {
            running: Version::parse(VERSION).expect("a version of ours"),
            kind,
            pending: Mutex::new(None),
            checking: Default::default(),
            tidied: Once::new(),
            feeds,
            key: sign::key(),
            spool,
        }
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Option<Pending>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks on `channel`, and fetches what it finds. `told` hears of it, and
    /// nothing at all where there is nothing new.
    pub async fn check(&self, channel: Channel, told: impl Fn(UpdateStatus)) -> Result<(), String> {
        let _alone = self.checking.lock().await;
        // Never by a debug build, whose home may be a release's.
        if !cfg!(debug_assertions) {
            self.tidied.call_once(|| self.tidy(channel));
        }
        // What the other channel offered is no longer what the reader asked for,
        // and a file gone from the disk is one to fetch again.
        let kept = self.held().clone();
        let kept = kept.filter(|p| p.channel == channel && self.verify(p).is_ok());
        let have = kept.map(|p| p.version);
        self.held().take_if(|p| have.as_ref() != Some(&p.version));
        let mut feed = feed::read(&self.feeds, channel).await?;
        // A beta ships no MSI, so without this a reader of one would miss a
        // stable fix that a later beta has taken the place of.
        if self.kind == Kind::Msi && channel == Channel::Beta && self.file(&feed).is_none() {
            feed = feed::read(&self.feeds, Channel::Stable).await?;
        }
        if have.as_ref() == Some(&feed.version) {
            // Said again: a window reloaded since has forgotten it.
            let version = feed.version.to_string();
            let notes = feed.notes;
            told(UpdateStatus::Ready { version, notes });
            return Ok(());
        }
        if !wanted(&feed.version, &self.running, have.as_ref(), channel) {
            return Ok(());
        }
        let Some(file) = self.file(&feed).cloned() else {
            // A release whose Windows job failed. Elsewhere a missing file is a
            // release gone wrong.
            if cfg!(windows) {
                log::info!("{} has no {} file", feed.version, self.kind.keys()[0]);
                return Ok(());
            }
            return Err(format!("{} has no {} file", feed.version, self.kind.keys()[0]));
        };
        let version = feed.version;
        let pending = Pending {
            channel,
            file: self.spool.join(format!("Dray-{version}.{}", self.kind.ending())),
            version: version.clone(),
            signature: file.signature.clone(),
        };
        sign::names(&pending.signature, &version)?;
        if self.verify(&pending).is_err() {
            // One already on offer keeps its button: a bar in its place would be
            // stranded there by a download that fails.
            let quiet = have.is_some();
            let bar = |percent| {
                if !quiet {
                    let version = version.to_string();
                    told(UpdateStatus::Downloading { version, percent });
                }
            };
            self.fetch(&file, &pending, bar).await?;
        }
        let kept = pending.file.clone();
        // Waits out an install under way, which reads the file this replaces.
        self.held().replace(pending);
        self.sweep(&kept);
        told(UpdateStatus::Ready {
            version: version.to_string(),
            notes: feed.notes,
        });
        Ok(())
    }

    /// What `feed` has for this install.
    fn file<'a>(&self, feed: &'a feed::Feed) -> Option<&'a File> {
        self.kind.keys().iter().find_map(|key| feed.platforms.get(key))
    }

    /// Whether the file on disk is still the release it was offered as.
    pub fn verify(&self, pending: &Pending) -> Result<(), String> {
        let bytes = std::fs::read(&pending.file).map_err(|e| e.to_string())?;
        sign::check(&bytes, &pending.signature, &self.key, &pending.version)
    }

    async fn fetch(&self, file: &File, pending: &Pending, bar: impl Fn(Option<u8>)) -> Result<(), String> {
        folder(&self.spool).map_err(|e| format!("{}: {e}", self.spool.display()))?;
        bar(None);
        let part = pending.file.with_extension("part");
        let done = match download(&file.url, &part, bar).await {
            Ok(()) => std::fs::rename(&part, &pending.file).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        };
        let done = done.and_then(|()| self.verify(pending));
        if done.is_err() {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&pending.file);
        }
        done
    }

    /// Clears away what this app has no more use for, the release it was itself
    /// installed from above all. For a run's first check, before it fetches: a
    /// window reloaded later may find a download under way.
    fn tidy(&self, channel: Channel) {
        for file in std::fs::read_dir(&self.spool).into_iter().flatten().flatten() {
            let name = file.file_name();
            let version = name.to_str().and_then(|name| {
                let version = name.strip_prefix("Dray-")?.strip_suffix(self.kind.ending())?;
                Version::parse(version.strip_suffix('.')?).ok()
            });
            if !version.is_some_and(|version| wanted(&version, &self.running, None, channel)) {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }

    /// Leaves nothing behind, for an app that is about to be another.
    pub fn clear(&self) {
        let _ = std::fs::remove_dir_all(&self.spool);
    }

    /// Clears away every release but `kept`. Windows holds on to an installer
    /// that still runs, which goes the next time.
    fn sweep(&self, kept: &Path) {
        for file in std::fs::read_dir(&self.spool).into_iter().flatten().flatten() {
            if file.path() != kept {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }
}

/// The spool, the reader's alone: what is in it is about to be run.
fn folder(at: &Path) -> std::io::Result<()> {
    let mut made = std::fs::DirBuilder::new();
    made.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
    made.create(at)
}

async fn download(url: &str, to: &Path, bar: impl Fn(Option<u8>)) -> Result<(), String> {
    let late = |_| "the download stopped coming".to_string();
    let asked = dray_core::http().get(url).send();
    let answer = tokio::time::timeout(STALLED, asked).await.map_err(late)?;
    let mut answer = answer.and_then(|r| r.error_for_status()).map_err(said)?;
    let whole = answer.content_length().filter(|n| *n > 0);
    let mut file = tokio::fs::File::create(to).await.map_err(|e| e.to_string())?;
    let (mut have, mut shown) = (0, None);
    while let Some(chunk) = tokio::time::timeout(STALLED, answer.chunk())
        .await
        .map_err(late)?
        .map_err(said)?
    {
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        have += chunk.len() as u64;
        // Thousands of chunks, and a hundred of them worth a redraw.
        let percent = whole.map(|whole| (have * 100 / whole).min(100) as u8);
        if percent != shown {
            shown = percent;
            bar(percent);
        }
    }
    file.sync_all().await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::{Read, Write};
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::*;

    /// The file each release of the fixture is, signed for more than one version
    /// by a key made for this test and thrown away.
    const FILE: &[u8] = b"\x7fELF a newer Dray\n";

    fn signed() -> Value {
        serde_json::from_str(include_str!("../fixtures/signed.json")).unwrap()
    }

    /// What is served, by path, and what was asked for.
    #[derive(Clone, Default)]
    struct Site {
        at: String,
        serves: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Site {
        fn open() -> Site {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", listener.local_addr().unwrap());
            let site = Site { at, ..Site::default() };
            let own = site.clone();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let mut head = [0; 4096];
                    let read = stream.read(&mut head).unwrap_or(0);
                    let head = String::from_utf8_lossy(&head[..read]).to_string();
                    let path = head.split(' ').nth(1).unwrap_or_default().to_string();
                    own.asked.lock().unwrap().push(path.clone());
                    let body = own.serves.lock().unwrap().get(&path).cloned();
                    let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
                    let body = body.unwrap_or_default();
                    let head = format!(
                        "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(&[head.as_bytes(), &body].concat());
                }
            });
            site
        }

        fn serve(&self, path: &str, body: &[u8]) {
            self.serves.lock().unwrap().insert(path.into(), body.into());
        }

        /// Puts `version` on a channel, signed as `signed_as`.
        fn offers(&self, channel: Channel, version: &str, signed_as: &str) {
            self.offers_to(&Kind::AppImage(PathBuf::new()), channel, version, signed_as);
        }

        /// The same, for the installs of one kind alone.
        fn offers_to(&self, kind: &Kind, channel: Channel, version: &str, signed_as: &str) {
            let key = kind.keys()[0].clone();
            let file = json!({
                "url": format!("{}/file", self.at),
                "signature": signed()["signatures"][signed_as],
            });
            let feed = json!({ "version": version, "notes": "New", "platforms": { key: file } });
            self.serve(&format!("/{}", feed::name(channel)), feed.to_string().as_bytes());
        }

        fn fetched(&self) -> usize {
            self.asked.lock().unwrap().iter().filter(|p| *p == "/file").count()
        }
    }

    fn updater(site: &Site, spool: &Path) -> Updater {
        Updater {
            running: Version::parse("1.0.0-beta.1").unwrap(),
            key: signed()["key"].as_str().unwrap().into(),
            ..Updater::new(site.at.clone(), Kind::AppImage(PathBuf::new()), spool.into())
        }
    }

    fn check(updater: &Updater, channel: Channel) -> (Result<(), String>, Vec<UpdateStatus>) {
        let told = Mutex::new(Vec::new());
        let done = crate::rt().block_on(updater.check(channel, |s| told.lock().unwrap().push(s)));
        (done, told.into_inner().unwrap())
    }

    fn ready(version: &str) -> UpdateStatus {
        UpdateStatus::Ready {
            version: version.into(),
            notes: Some("New".into()),
        }
    }

    fn pending(updater: &Updater) -> Option<String> {
        updater.held().as_ref().map(|p| p.version.to_string())
    }

    fn world() -> (Site, PathBuf) {
        let site = Site::open();
        site.serve("/file", FILE);
        (site, std::env::temp_dir().join(ui_base::new_id()))
    }

    #[test]
    fn a_release_is_fetched_once_and_waits_through_a_restart() {
        let (site, spool) = world();
        site.offers(Channel::Beta, "1.0.0-beta.2", "1.0.0-beta.2");
        let first = updater(&site, &spool);
        let bar = |percent| UpdateStatus::Downloading {
            version: "1.0.0-beta.2".into(),
            percent,
        };
        let told = vec![bar(None), bar(Some(100)), ready("1.0.0-beta.2")];
        assert_eq!(check(&first, Channel::Beta), (Ok(()), told));
        assert_eq!(std::fs::read(&first.held().as_ref().unwrap().file).unwrap(), FILE);
        let again = check(&first, Channel::Beta);
        assert_eq!(
            again,
            (Ok(()), vec![ready("1.0.0-beta.2")]),
            "for a window since reloaded"
        );
        assert_eq!(site.fetched(), 1);

        let next = updater(&site, &spool);
        assert_eq!(check(&next, Channel::Beta), (Ok(()), vec![ready("1.0.0-beta.2")]));
        assert_eq!(site.fetched(), 1);

        site.offers(Channel::Beta, "1.0.0-beta.3", "1.0.0-beta.3");
        let told = check(&next, Channel::Beta).1;
        assert_eq!(told, [ready("1.0.0-beta.3")], "with no bar over the one ready");
        assert_eq!(std::fs::read_dir(&spool).unwrap().count(), 1, "the older one goes");
        std::fs::remove_dir_all(spool).unwrap();
    }

    #[test]
    fn an_msi_on_beta_reads_stable_where_beta_has_none() {
        let (site, spool) = world();
        site.offers(Channel::Beta, "1.0.0-beta.3", "1.0.0-beta.3");
        site.offers_to(&Kind::Msi, Channel::Stable, "1.0.0-beta.2", "1.0.0-beta.2");
        let mut msi = updater(&site, &spool);
        msi.kind = Kind::Msi;
        assert_eq!(check(&msi, Channel::Beta).0, Ok(()));
        assert_eq!(pending(&msi).as_deref(), Some("1.0.0-beta.2"));
        assert_eq!(check(&msi, Channel::Beta), (Ok(()), vec![ready("1.0.0-beta.2")]));

        site.offers_to(&Kind::Msi, Channel::Beta, "1.0.0-beta.3", "1.0.0-beta.3");
        assert_eq!(check(&msi, Channel::Beta).0, Ok(()));
        assert_eq!(pending(&msi).as_deref(), Some("1.0.0-beta.3"), "Beta's own comes first");
        std::fs::remove_dir_all(spool).unwrap();
    }

    #[test]
    fn two_checks_at_once_fetch_it_once() {
        let (site, spool) = world();
        site.offers(Channel::Beta, "1.0.0-beta.2", "1.0.0-beta.2");
        let updater = updater(&site, &spool);
        std::thread::scope(|s| {
            let both = [(); 2].map(|()| s.spawn(|| check(&updater, Channel::Beta).0));
            for one in both {
                one.join().unwrap().unwrap();
            }
        });
        assert_eq!(site.fetched(), 1);
        std::fs::remove_dir_all(spool).unwrap();
    }

    #[test]
    fn a_file_that_is_not_the_release_offered_is_refused() {
        let (site, spool) = world();
        let updater = updater(&site, &spool);
        for signed_as in ["1.0.0-beta.3", "none"] {
            site.offers(Channel::Beta, "1.0.0-beta.2", signed_as);
            assert!(check(&updater, Channel::Beta).0.is_err(), "{signed_as}");
        }
        assert_eq!(site.fetched(), 0, "nor is it fetched to find that out");
        site.offers(Channel::Beta, "1.0.0-beta.2", "1.0.0-beta.2");
        site.serve("/file", b"\x7fELF someone else's\n");
        assert!(check(&updater, Channel::Beta).0.is_err());
        assert_eq!(pending(&updater), None);
        assert_eq!(std::fs::read_dir(&spool).unwrap().count(), 0, "and none of it is kept");
        std::fs::remove_dir_all(spool).unwrap();
    }

    #[test]
    fn what_was_installed_is_cleared_away_and_what_waits_is_not() {
        let (site, spool) = world();
        let updater = updater(&site, &spool);
        folder(&spool).unwrap();
        let left = |channel| {
            for version in ["0.52.1", "1.0.0-beta.1", "1.0.0-beta.2"] {
                std::fs::write(spool.join(format!("Dray-{version}.AppImage")), FILE).unwrap();
            }
            std::fs::write(spool.join("Dray-1.0.0-beta.2.part"), FILE).unwrap();
            updater.tidy(channel);
            let mut left: Vec<_> = std::fs::read_dir(&spool)
                .unwrap()
                .map(|f| f.unwrap().file_name().into_string().unwrap())
                .collect();
            left.sort();
            left
        };
        assert_eq!(left(Channel::Beta), ["Dray-1.0.0-beta.2.AppImage"]);
        let kept = ["Dray-0.52.1.AppImage", "Dray-1.0.0-beta.2.AppImage"];
        assert_eq!(left(Channel::Stable), kept, "the way back waits through a restart too");
        updater.clear();
        assert!(!spool.exists());
    }

    #[test]
    fn one_changed_on_disk_is_fetched_again() {
        let (site, spool) = world();
        site.offers(Channel::Beta, "1.0.0-beta.2", "1.0.0-beta.2");
        let first = updater(&site, &spool);
        check(&first, Channel::Beta).0.unwrap();
        let held = first.held().clone().unwrap();
        std::fs::write(&held.file, "changed").unwrap();
        assert!(first.verify(&held).is_err(), "nor would it be installed");
        check(&updater(&site, &spool), Channel::Beta).0.unwrap();
        assert_eq!(std::fs::read(&held.file).unwrap(), FILE);
        std::fs::remove_file(&held.file).unwrap();
        check(&first, Channel::Beta).0.unwrap();
        assert_eq!(std::fs::read(&held.file).unwrap(), FILE, "in one run too");
        std::fs::remove_dir_all(spool).unwrap();
    }

    #[test]
    fn leaving_beta_drops_its_release_for_the_stable_one() {
        let (site, spool) = world();
        site.offers(Channel::Beta, "1.0.0-beta.2", "1.0.0-beta.2");
        site.offers(Channel::Stable, "0.52.1", "0.52.1");
        let updater = updater(&site, &spool);
        check(&updater, Channel::Beta).0.unwrap();
        assert_eq!(check(&updater, Channel::Stable).1.last(), Some(&ready("0.52.1")));
        assert_eq!(pending(&updater).as_deref(), Some("0.52.1"));
        check(&updater, Channel::Beta).0.unwrap();
        assert_eq!(pending(&updater).as_deref(), Some("1.0.0-beta.2"));
        std::fs::remove_dir_all(spool).unwrap();
    }

    #[test]
    fn a_feed_with_nothing_for_this_system_says_so() {
        let (site, spool) = world();
        site.serve("/rune-beta.json", br#"{"version":"1.0.0-beta.2","platforms":{}}"#);
        let done = check(&updater(&site, &spool), Channel::Beta).0;
        assert_eq!(done.is_ok(), cfg!(windows));
        assert!(
            check(&updater(&site, &spool), Channel::Stable).0.is_err(),
            "no feed at all"
        );
    }
}
