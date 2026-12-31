//! Every session's tabs as `cef.rs` keeps them, whatever draws their pages.
//!
//! A tab outlives its page: one saved at the last quit, or discarded, has none
//! until it is woken.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;
use ui_pages::browser_pane::policy::extension_origin;

use super::history::{SavedTab, Strip};

/// A page as its engine tells of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub url: String,
    pub title: String,
    pub favicon: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub error: Option<String>,
    pub crashed: bool,
    /// The last address the engine would not go to, said until it is sent elsewhere.
    pub refused: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tab {
    pub id: i32,
    pub session: String,
    /// Its page in the engine. `None` while discarded.
    pub page: Option<u64>,
    pub url: String,
    pub title: String,
    pub favicon: String,
    /// The colour at the top of the page, kept across a navigation until the
    /// next page reports its own.
    pub background: Option<String>,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub error: Option<String>,
    /// The failure a load set aside on starting, put back if that load never
    /// commits: Chromium retries an error page by itself, and says nothing of
    /// a retry that fails again.
    pub held_error: Option<String>,
    /// Its page crashed, and no other has come up since.
    pub crashed: bool,
    /// Whether the main frame committed a document since the load began.
    pub committed: bool,
    /// Whether its page has shown a document, which one refused later leaves up.
    pub landed: bool,
    /// An address asked for, and the one the page was on. It shows until the page moves.
    pub asked: Option<(String, String)>,
    pub opener: Option<i32>,
    pub waking: bool,
    /// The reader opened it, or has had it on screen.
    pub readers: bool,
}

impl Tab {
    /// Takes in what the page says of itself now. True where the load just ended.
    pub fn read(&mut self, mut now: Seen) -> bool {
        if self.crashed && !now.crashed {
            (self.error, self.held_error) = (None, None);
        }
        if now.loading && !self.loading {
            self.held_error = self.error.take();
            self.committed = false;
        }
        let ended = self.loading && !now.loading;
        if ended && !self.committed {
            self.asked = None;
        }
        if !now.loading {
            // A press on a `mailto:` link is refused too, and the page it is on is fine.
            let refused = now.refused.filter(|_| !self.landed);
            self.landed |= ended && refused.is_none() && now.error.is_none();
            now.error = now.error.or(refused);
            if now.error.is_some() {
                self.error = now.error;
            } else if ended && !self.committed {
                self.error = self.held_error.take();
            }
            self.held_error = None;
            self.waking = false;
        }
        self.loading = now.loading;
        self.crashed = now.crashed;
        self.can_go_back = now.can_go_back;
        self.can_go_forward = now.can_go_forward;
        self.title = now.title;
        self.favicon = now.favicon;
        self.asked = self.asked.take().filter(|(_, was)| *was == now.url);
        if self.asked.is_none() {
            self.url = now.url;
        }
        ended
    }

    /// Whether it shows an extension's own page, or is on its way to one. Those are the reader's
    /// alone: an agent never hears of the tab.
    pub fn of_extension(&self) -> bool {
        let asked = self.asked.iter().flat_map(|(to, was)| [to, was]);
        asked.chain([&self.url]).any(|url| extension_origin(url))
    }

    /// The main frame has a new document.
    pub fn commit(&mut self) {
        self.committed = true;
        self.landed = true;
        self.asked = None;
    }

    /// Drawn at once, as a browser does: a page that never answers would never
    /// show what was asked for.
    pub fn ask(&mut self, url: &str) {
        self.asked = Some((url.into(), std::mem::replace(&mut self.url, url.into())));
        self.loading = true;
        self.error = None;
        self.held_error = None;
        self.committed = false;
    }

    /// [`Tab::ask`] on a page that is still blank, as an extension's opens.
    pub fn opens(&mut self, url: &str) {
        self.url = "about:blank".into();
        self.ask(url);
    }

    /// Its page is being made again.
    pub fn woke(&mut self, page: u64) {
        self.page = Some(page);
        self.landed = false;
        self.waking = true;
        self.loading = true;
        // Said of the page before, or of a Chromium that was not there yet.
        self.error = None;
        self.held_error = None;
        self.committed = false;
    }

    /// Its page is gone, and the tab stays.
    pub fn slept(&mut self) -> Option<u64> {
        self.waking = false;
        self.loading = false;
        if std::mem::take(&mut self.crashed) {
            self.error = None;
        }
        self.asked = None;
        self.can_go_back = false;
        self.can_go_forward = false;
        self.page.take()
    }
}

/// One tab as the pane reads it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    id: i32,
    url: String,
    title: String,
    favicon: String,
    loading: bool,
    active: bool,
    can_go_back: bool,
    can_go_forward: bool,
    error: Option<String>,
    crashed: bool,
    discarded: bool,
    background: Option<String>,
}

/// Every session's tabs in one list, in the order their strips draw them.
#[derive(Default)]
pub struct Tabs {
    pub all: Vec<Tab>,
    active: HashMap<String, i32>,
    last: i32,
    /// Sessions whose tabs moved since [`Tabs::moved`].
    moved: BTreeSet<String>,
}

impl Tabs {
    pub fn get(&self, id: i32) -> Option<&Tab> {
        self.all.iter().find(|t| t.id == id)
    }

    /// The tab a page is drawn for.
    pub fn of_page(&self, page: u64) -> Option<i32> {
        self.all.iter().find(|t| t.page == Some(page)).map(|t| t.id)
    }

    pub fn active(&self, session: &str) -> Option<i32> {
        self.active.get(session).copied()
    }

    pub fn is_active(&self, tab: &Tab) -> bool {
        self.active(&tab.session) == Some(tab.id)
    }

    /// The tab a reader's control acts on: a split pane names its own, anything
    /// else means the active one. A tab of another session is never taken.
    pub fn reader(&self, session: &str, tab: Option<i32>) -> Option<i32> {
        match tab {
            Some(id) => self.get(id).filter(|t| t.session == session).map(|t| t.id),
            None => self.active(session),
        }
    }

    /// Adds a tab at the end of its session's strip.
    pub fn add(&mut self, mut tab: Tab) -> i32 {
        self.last += 1;
        tab.id = self.last;
        self.touch(&tab.session);
        self.all.push(tab);
        self.last
    }

    /// Puts back the tabs a session had at the last quit, asleep.
    pub fn restore(&mut self, session: &str, strip: Strip) {
        let ids: Vec<i32> = strip
            .tabs
            .into_iter()
            .map(|saved| {
                self.add(Tab {
                    session: session.into(),
                    url: saved.url,
                    title: saved.title,
                    favicon: saved.favicon,
                    // What is saved doesn't say, and the reader may have looked at it.
                    readers: true,
                    ..Tab::default()
                })
            })
            .collect();
        let active = strip.active.and_then(|i| ids.get(i)).or(ids.last());
        if let Some(active) = active {
            self.activate(*active);
        }
        // What was just read off the disk need not go back there.
        self.moved.remove(session);
    }

    pub fn activate(&mut self, id: i32) {
        if let Some(session) = self.get(id).map(|t| t.session.clone()) {
            self.touch(&session);
            self.active.insert(session, id);
        }
    }

    /// Drops a tab. The last one left takes its place on screen.
    pub fn remove(&mut self, id: i32) -> Option<Tab> {
        let at = self.all.iter().position(|t| t.id == id)?;
        let gone = self.all.remove(at);
        self.touch(&gone.session);
        if self.is_active(&gone) {
            let left = self.all.iter().rev().find(|t| t.session == gone.session).map(|t| t.id);
            match left {
                Some(left) => drop(self.active.insert(gone.session.clone(), left)),
                None => drop(self.active.remove(&gone.session)),
            }
        }
        Some(gone)
    }

    /// Moves a tab to place `to` in its session's strip.
    pub fn move_to(&mut self, session: &str, id: i32, to: usize) {
        if let Some(from) = self.all.iter().position(|t| t.id == id && t.session == session) {
            move_among(&mut self.all, from, to, |t| t.session == session);
            self.touch(session);
        }
    }

    /// Changes a tab, noting whether that moved anything.
    pub fn change<R>(&mut self, id: i32, f: impl FnOnce(&mut Tab) -> R) -> Option<R> {
        let tab = self.all.iter_mut().find(|t| t.id == id)?;
        let before = tab.clone();
        let out = f(tab);
        if *tab != before {
            self.moved.insert(before.session);
        }
        Some(out)
    }

    pub fn touch(&mut self, session: &str) {
        self.moved.insert(session.into());
    }

    /// The sessions whose tabs moved since this was last asked.
    pub fn moved(&mut self) -> BTreeSet<String> {
        std::mem::take(&mut self.moved)
    }

    pub fn info(&self, session: &str) -> Vec<TabInfo> {
        let mine = self.all.iter().filter(|t| t.session == session);
        mine.map(|t| TabInfo {
            id: t.id,
            url: t.url.clone(),
            title: t.title.clone(),
            favicon: t.favicon.clone(),
            loading: t.loading,
            active: self.is_active(t),
            can_go_back: t.can_go_back,
            can_go_forward: t.can_go_forward,
            error: t.error.clone(),
            crashed: t.crashed,
            discarded: t.page.is_none(),
            background: t.background.clone(),
        })
        .collect()
    }

    /// A session's tabs as they go to disk.
    pub fn strip(&self, session: &str) -> Strip {
        let mine: Vec<&Tab> = self.all.iter().filter(|t| t.session == session).collect();
        Strip {
            active: mine.iter().position(|t| self.is_active(t)),
            tabs: mine
                .iter()
                .map(|t| SavedTab {
                    url: t.url.clone(),
                    title: t.title.clone(),
                    favicon: t.favicon.clone(),
                })
                .collect(),
        }
    }
}

/// Moves `v[from]` to place `to` among the items `mine` picks, leaving every
/// other item where it is.
fn move_among<T>(v: &mut Vec<T>, from: usize, to: usize, mine: impl Fn(&T) -> bool) {
    let item = v.remove(from);
    let places: Vec<usize> = (0..v.len()).filter(|&i| mine(&v[i])).collect();
    let at = match places.get(to) {
        Some(&i) => i,
        None => places.last().map_or(from, |&i| i + 1),
    };
    v.insert(at, item);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_extensions_tab_is_known_before_its_page_is_there() {
        const PAGE: &str = "chrome-extension://nngceckbapebfimnlniiiahkandclblb/popup/index.html";
        let seen = |url: &str| Seen {
            url: url.into(),
            loading: true,
            ..Seen::default()
        };
        let mut tab = Tab {
            url: "about:blank".into(),
            ..Tab::default()
        };
        assert!(!tab.of_extension());
        tab.opens(PAGE);
        tab.read(seen("about:blank"));
        assert!(tab.of_extension(), "the page has not moved yet");
        tab.read(seen(PAGE));
        tab.commit();
        assert!(tab.of_extension());
        tab.slept();
        assert!(tab.of_extension(), "asleep");
        tab.read(seen("https://acme.dev/"));
        assert!(!tab.of_extension());
    }

    #[test]
    fn moves_within_one_session_only() {
        // a/b are two sessions interleaved in one list.
        let mut v = vec!["a1", "b1", "a2", "b2", "a3"];
        let a = |t: &&str| t.starts_with('a');
        move_among(&mut v, 0, 2, a);
        assert_eq!(v, ["b1", "a2", "b2", "a3", "a1"]);
        move_among(&mut v, 4, 0, a);
        assert_eq!(v, ["b1", "a1", "a2", "b2", "a3"]);
        move_among(&mut v, 1, 1, a);
        assert_eq!(v, ["b1", "a2", "b2", "a1", "a3"]);
        let mut solo = vec!["a1"];
        move_among(&mut solo, 0, 0, a);
        assert_eq!(solo, ["a1"]);
    }

    fn at(url: &str, loading: bool) -> Seen {
        Seen {
            url: url.into(),
            loading,
            ..Seen::default()
        }
    }

    fn page(url: &str) -> Tab {
        let mut tab = Tab {
            page: Some(1),
            ..Tab::default()
        };
        tab.read(at(url, true));
        tab.commit();
        assert!(tab.read(at(url, false)));
        tab
    }

    #[test]
    fn a_failure_outlives_a_retry_that_says_nothing() {
        let mut tab = page("http://a.test/");
        tab.read(at("http://a.test/", true));
        assert_eq!(tab.error, None);
        let refused = Some("ERR_CONNECTION_REFUSED".to_string());
        tab.read(Seen {
            error: refused.clone(),
            ..at("http://a.test/", false)
        });
        assert_eq!(tab.error, refused);
        // Chromium's own retry clears it while it runs, and puts it back.
        tab.read(at("http://a.test/", true));
        assert_eq!(tab.error, None);
        tab.read(at("http://a.test/", false));
        assert_eq!(tab.error, refused);
        // One that lands a page does not.
        tab.read(at("http://a.test/", true));
        tab.commit();
        tab.read(at("http://a.test/", false));
        assert_eq!(tab.error, None);
    }

    #[test]
    fn a_crash_lasts_until_a_page_takes_its_place() {
        let dead = |loading| Seen {
            error: Some("page_crashed".into()),
            crashed: true,
            ..at("http://a.test/", loading)
        };
        let mut tab = page("http://a.test/");
        tab.read(dead(false));
        assert!(tab.crashed && tab.error.is_some());
        tab.read(dead(true));
        assert!(tab.crashed, "its reload is on the way");
        // It crashed again before it was up.
        tab.read(dead(false));
        assert!(tab.crashed && tab.error.is_some());
        // Back too soon for its load to be seen.
        tab.read(at("http://a.test/", false));
        assert_eq!((tab.crashed, &tab.error), (false, &None));

        tab.read(dead(false));
        tab.ask("http://b.test/");
        assert!(tab.crashed, "nothing answered yet");
        tab.commit();
        tab.read(at("http://b.test/", true));
        tab.read(at("http://b.test/", false));
        assert_eq!((tab.crashed, &tab.error), (false, &None));

        tab.read(dead(false));
        tab.slept();
        assert_eq!((tab.crashed, &tab.error), (false, &None));
    }

    #[test]
    fn a_refused_address_fails_only_a_tab_with_no_page() {
        let refused = |url: &str, loading| Seen {
            refused: Some("browser.address.web".into()),
            ..at(url, loading)
        };
        let mut tab = page("http://a.test/");
        tab.read(refused("http://a.test/", false));
        assert_eq!(tab.error, None, "a mailto link was pressed");
        // Sent on by the address asked for to one it may not go to.
        tab.ask("http://b.test/");
        tab.read(refused("http://a.test/", false));
        assert_eq!((tab.url.as_str(), &tab.error), ("http://a.test/", &None));

        let mut tab = Tab::default();
        tab.woke(1);
        tab.read(refused("http://b.test/", false));
        tab.read(refused("http://b.test/", false));
        assert!(tab.error.is_some(), "there is nothing else to show");
    }

    #[test]
    fn an_address_shows_before_its_page_answers() {
        let mut tab = page("http://a.test/");
        tab.ask("http://b.test/");
        tab.read(at("http://a.test/", true));
        assert_eq!((tab.url.as_str(), tab.loading), ("http://b.test/", true));
        tab.read(at("http://b.test/landed", true));
        assert_eq!(tab.url, "http://b.test/landed");
        // Back where it was, by a page that loads there again.
        tab.ask("http://b.test/landed#x");
        tab.commit();
        tab.read(at("http://b.test/landed", false));
        assert_eq!(tab.url, "http://b.test/landed");
    }

    #[test]
    fn closing_the_active_tab_shows_the_last_one() {
        let mut tabs = Tabs::default();
        let tab = |session: &str| Tab {
            session: session.into(),
            ..Tab::default()
        };
        let ids: Vec<i32> = ["a", "a", "b", "a"].iter().map(|s| tabs.add(tab(s))).collect();
        tabs.activate(ids[0]);
        tabs.activate(ids[2]);
        tabs.remove(ids[1]);
        assert_eq!(tabs.active("a"), Some(ids[0]));
        tabs.remove(ids[0]);
        assert_eq!(tabs.active("a"), Some(ids[3]));
        tabs.remove(ids[3]);
        assert_eq!((tabs.active("a"), tabs.active("b")), (None, Some(ids[2])));
        assert_eq!(tabs.reader("a", Some(ids[2])), None);
    }

    #[test]
    fn a_strip_comes_back_as_it_was_and_asleep() {
        let mut tabs = Tabs::default();
        for url in ["http://a.test/", "http://b.test/"] {
            let id = tabs.add(Tab {
                session: "s".into(),
                page: Some(7),
                url: url.into(),
                ..Tab::default()
            });
            tabs.activate(id);
        }
        tabs.activate(1);
        let saved = tabs.strip("s");
        let mut next = Tabs::default();
        next.restore("s", saved);
        assert!(next.moved().is_empty());
        assert!(next.all.iter().all(|t| t.page.is_none() && t.readers));
        let shown = next.active("s").and_then(|id| next.get(id));
        assert_eq!(shown.map(|t| t.url.as_str()), Some("http://a.test/"));
    }

    #[test]
    fn only_a_real_change_is_told() {
        let mut tabs = Tabs::default();
        let id = tabs.add(Tab {
            session: "s".into(),
            ..page("http://a.test/")
        });
        tabs.moved();
        tabs.change(id, |t| t.read(at("http://a.test/", false)));
        assert!(tabs.moved().is_empty());
        tabs.change(id, |t| t.title = "A".into());
        assert_eq!(tabs.moved().into_iter().collect::<Vec<_>>(), ["s"]);
    }
}
