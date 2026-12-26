//! The pull request each branch is marked with, per repo. `usePrMarks.ts`.
//!
//! It asks for nothing itself: it says what to [`Ask`], is handed the time and
//! the answers, and says when it next has something to do. One read per repo
//! and not per session, since `gh` costs most of a second and every read spends
//! the hourly budget each agent shares.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use crate::every::Every;
use crate::paths::{in_repo, server_of_path};
use crate::pr::*;
use crate::types::*;

const SECOND: i64 = 1000;
/// How long an answer counts as fresh. A mark a minute late costs nothing.
const FRESH: i64 = 120 * SECOND;
/// The gap between reads of a repo holding an open pull request. A second short
/// of 30, since the server reads several repos in one query.
const OPEN_POLL: i64 = 29 * SECOND;
/// The gap while the window is away, for repos whose marks decide something off screen.
const BACKGROUND_POLL: i64 = 5 * 60 * SECOND;
/// How often repos owed a read are looked at; each waits [`marks_retry_delay`].
const RETRY_TICK: i64 = 15 * SECOND;
/// How long one key is waited on before its repo is tried through the next: a
/// sandbox's `gh` can hang.
const ATTEMPT: i64 = 20 * SECOND;
/// How long one read holds its key's slot before it counts as failed.
const CALL: i64 = 60 * SECOND;

/// A `pr_marks` call to make. Its answer goes to [`Marks::land`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ask {
    pub id: u64,
    pub cwd: String,
    pub listing: bool,
}

/// What to keep read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    /// Every repo on screen, by checkout path or [`slug_key`].
    pub paths: Vec<String>,
    /// Those still read while the window is in the background.
    pub background: Vec<String>,
    /// Those the pull requests page lists, whose reads ask for titles.
    pub listed: Vec<String>,
}

/// What is held of one key.
#[derive(Default)]
struct Held {
    /// The last answer whole, in its order: newest first. `None` before one.
    marks: Option<Vec<PrMark>>,
    /// Where in `marks` each branch's pick is.
    picks: HashMap<String, usize>,
    /// The repo these came from. Keys sharing one are read once.
    repo: Option<String>,
    slug: Option<String>,
    /// Failed reads in a row since a good one, and when the last was.
    failures: Option<(u32, i64)>,
    error: Option<PrUnavailable>,
    fetched_at: Option<i64>,
    /// When the answer was asked for, which is what it is true of.
    asked_at: Option<i64>,
    listed_at: Option<i64>,
    /// On [`Marks::clock`]: when a pull request here last changed under us, and
    /// when the read that answered started.
    changed: u64,
    answered: u64,
}

/// One read, from being asked for to landing.
#[derive(Clone)]
struct Reading {
    chase: u64,
    /// The branch whose panel read set this off, which must not be told of it:
    /// the two would answer each other forever.
    except: Option<String>,
}

/// The one read out for a key, and those waiting their turn behind it.
struct Slot {
    id: u64,
    started: u64,
    listing: bool,
    asked: i64,
    deadline: i64,
    reading: Reading,
    waiting: VecDeque<Reading>,
}

/// One repo being read through each of its keys in turn until one answers.
struct Chase {
    id: u64,
    /// The `load` it belongs to.
    load: u64,
    path: String,
    next: VecDeque<String>,
    deadline: i64,
    except: Option<String>,
}

pub(crate) struct Marks {
    held: BTreeMap<String, Held>,
    slots: BTreeMap<String, Slot>,
    chases: Vec<Chase>,
    /// Ticks for reads starting and pull requests changing, so an answer can be
    /// judged against both: one asked before a merge cannot describe it.
    clock: u64,
    /// When every repo last changed under a write.
    all_changed: u64,
    last_id: u64,
    watch: Watch,
    /// The repo the composer's `#` menu lists from.
    mention: Option<String>,
    paths: Vec<String>,
    listed: BTreeSet<String>,
    focused: bool,
    open_poll: Every,
    away_poll: Every,
    retry: Every,
    asks: Vec<Ask>,
    moved: Vec<(String, String)>,
    version: u64,
}

impl Default for Marks {
    fn default() -> Self {
        Marks {
            held: BTreeMap::new(),
            slots: BTreeMap::new(),
            chases: Vec::new(),
            clock: 0,
            all_changed: 0,
            last_id: 0,
            watch: Watch::default(),
            mention: None,
            paths: Vec::new(),
            listed: BTreeSet::new(),
            focused: true,
            open_poll: Every::default(),
            away_poll: Every::default(),
            retry: Every::default(),
            asks: Vec::new(),
            moved: Vec::new(),
            version: 0,
        }
    }
}

/// Open pull requests for the `#` menu.
#[derive(Debug, Default)]
pub struct Mentions<'a> {
    pub prs: Vec<&'a PrMark>,
    pub loading: bool,
    pub error: Option<&'a PrUnavailable>,
}

impl Marks {
    /// The calls to make now.
    pub fn take_asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }

    /// The branches a read found changed, as `(repo, branch)`, for the panel.
    pub fn take_moved(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.moved)
    }

    /// Moves when anything drawn from here does.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn watch(&mut self, watch: Watch, now: i64) {
        if self.watch != watch {
            self.watch = watch;
            self.rewatch(now);
        }
    }

    /// Lists `key` for the `#` menu while it is open.
    pub fn mention(&mut self, key: &str, now: i64) {
        if self.mention.as_deref() != Some(key) {
            self.mention = Some(key.into());
            self.rewatch(now);
        }
    }

    /// Stops listing `key`, unless another menu has opened on a repo of its own since.
    pub fn unmention(&mut self, key: &str, now: i64) {
        if self.mention.take_if(|held| held == key).is_some() {
            self.rewatch(now);
        }
    }

    fn rewatch(&mut self, now: i64) {
        let mut seen = HashSet::new();
        let paths: Vec<_> = self.watch.paths.iter().chain(&self.mention).cloned().collect();
        let paths: Vec<_> = paths.into_iter().filter(|p| seen.insert(p.clone())).collect();
        let listed = self.watch.listed.iter().chain(&self.mention).cloned().collect();
        let was: BTreeSet<_> = self.paths.iter().cloned().collect();
        let moved = self.listed != listed || was != paths.iter().cloned().collect();
        (self.paths, self.listed) = (paths, listed);
        if moved {
            self.load(false, None, None, now);
        }
        self.retime(now);
    }

    /// The window came to the front, or left it.
    pub fn focus(&mut self, on: bool, now: i64) {
        let returned = on && !self.focused;
        self.focused = on;
        if returned {
            let stale: Vec<_> = self
                .open_repos()
                .into_iter()
                .filter(|p| self.age(p, now) >= OPEN_POLL)
                .collect();
            if !stale.is_empty() {
                self.load(true, Some(stale), None, now);
            }
        }
        self.retime(now);
    }

    /// A machine came back. Its reads failed all the while it was down, and the
    /// backoff would leave its rows unmarked for minutes.
    pub fn server_back(&mut self, server: &str, now: i64) {
        let due: Vec<_> = self
            .paths
            .iter()
            .filter(|p| server_of_path(p) == server)
            .cloned()
            .collect();
        if due.is_empty() {
            return;
        }
        for path in &due {
            self.key(path).failures = None;
        }
        self.load(true, Some(due), None, now);
        self.retime(now);
    }

    /// The panel read a branch. Where its answer contradicts the mark, the repo
    /// is read again now, so the row is not a poll behind the pane beside it.
    pub fn panel_read(&mut self, cwd: &str, branch: &str, prs: &[PullRequest], now: i64) {
        let repo = self
            .held
            .iter()
            .filter(|(path, held)| held.marks.is_some() && in_repo(cwd, path))
            .map(|(path, _)| path.clone())
            .max_by_key(String::len);
        let Some(repo) = repo.filter(|repo| mark_disagrees(self.pr_for(repo, Some(branch)), prs)) else {
            return;
        };
        self.key(&repo).fetched_at = None;
        self.load(true, Some(vec![repo]), Some(branch.into()), now);
        self.retime(now);
    }

    /// Draws a pull request merged as soon as its merge succeeds, until the next
    /// read says: waiting for one drew the Merge button again for a beat.
    pub fn mark_merged(&mut self, repo: &str, number: u64, now: i64) {
        self.clock += 1;
        self.all_changed = self.clock;
        for key in self.sharing(repo) {
            let held = self.key(&key);
            let Some(marks) = &mut held.marks else { continue };
            let Some(pr) = marks.iter_mut().find(|pr| pr.number == number) else {
                continue;
            };
            pr.state = PrMarkState::Merged;
            let branch = pr.head_ref_name.clone();
            held.picks = picks(marks);
            // The read that would have told the panel now finds nothing changed.
            self.moved.push((key, branch));
            self.version += 1;
        }
        self.retime(now);
    }

    /// Reads every repo on screen, as a turn's end does: that is when a pull request appears.
    pub fn refresh(&mut self, now: i64) {
        self.load(true, None, None, now);
        self.retime(now);
    }

    /// Reads `paths` alone. [`Marks::refreshing`] answers for it until every one is settled.
    pub fn refresh_repos(&mut self, paths: Vec<String>, now: i64) -> u64 {
        let load = self.load(true, Some(paths), None, now);
        self.retime(now);
        load
    }

    pub fn refreshing(&self, load: u64) -> bool {
        self.chases.iter().any(|c| c.load == load)
    }

    /// Reads one repo an agent says it changed. Off screen it only stops being
    /// fresh, so arriving there reads it.
    pub fn refresh_repo(&mut self, repo: &str, now: i64) {
        self.clock += 1;
        let (keys, clock) = (self.sharing(repo), self.clock);
        for key in &keys {
            let held = self.key(key);
            (held.fetched_at, held.changed) = (None, clock);
        }
        let shown: Vec<_> = keys.into_iter().filter(|k| self.paths.contains(k)).collect();
        if !shown.is_empty() {
            self.load(true, Some(shown), None, now);
        }
        self.retime(now);
    }

    /// After a merge or a reopen: every repo stops being fresh, since the one
    /// that changed may have left the screen meanwhile, and those on screen are read.
    pub fn refresh_after_write(&mut self, now: i64) {
        self.clock += 1;
        self.all_changed = self.clock;
        self.held.values_mut().for_each(|h| h.fetched_at = None);
        self.refresh(now);
    }

    /// The next time [`Marks::tick`] has something to do.
    pub fn due(&self) -> Option<i64> {
        let slots = self.slots.values().map(|s| s.deadline);
        let chases = self.chases.iter().map(|c| c.deadline);
        let polls = [&self.open_poll, &self.away_poll, &self.retry]
            .into_iter()
            .filter_map(Every::due);
        slots.chain(chases).chain(polls).min()
    }

    pub fn tick(&mut self, now: i64) {
        let late: Vec<_> = self
            .slots
            .values()
            .filter(|s| s.deadline <= now)
            .map(|s| s.id)
            .collect();
        for id in late {
            let slow = "Error: gh took too long to answer";
            self.land(id, Err(PrUnavailable::Other(slow.into())), now);
        }
        // An answer from a key given up on still lands, judged by when it was asked.
        while let Some(at) = self.chases.iter().position(|c| c.deadline <= now) {
            self.advance(at, now);
        }
        if self.open_poll.fired(now) {
            self.load(true, Some(self.open_repos()), None, now);
        }
        if self.away_poll.fired(now) {
            self.load(true, Some(self.away_repos()), None, now);
        }
        if self.retry.fired(now) {
            let owed = |path: &String| {
                let failed = self.held.get(path)?.failures?;
                (now - failed.1 >= marks_retry_delay(failed.0)).then(|| path.clone())
            };
            let due: Vec<_> = self.owed().iter().filter_map(owed).collect();
            if !due.is_empty() {
                self.load(true, Some(due), None, now);
            }
        }
        self.retime(now);
    }

    /// One read's answer. One nobody waits for any more changes nothing.
    pub fn land(&mut self, id: u64, answer: Result<Vec<PrMark>, PrUnavailable>, now: i64) {
        let Some(path) = self.slots.iter().find(|(_, s)| s.id == id).map(|(p, _)| p.clone()) else {
            return;
        };
        let slot = self.slots.remove(&path).expect("just found");
        let done = match answer {
            Ok(marks) => {
                self.hold(&path, &slot, marks, now);
                true
            }
            Err(error) => {
                // Neither blanks the rows nor calls them fresh: a failed read says
                // nothing, and a stamp here would hide a merge behind an old answer.
                let held = self.key(&path);
                held.failures = (!error.gave_up()).then(|| (held.failures.map_or(1, |f| f.0 + 1), now));
                if held.error.as_ref() != Some(&error) {
                    held.error = Some(error);
                    self.version += 1;
                }
                false
            }
        };
        let mut waiting = slot.waiting;
        if let Some(next) = waiting.pop_front() {
            self.start(&path, next, waiting, now);
        }
        // Only while this is still the key its repo is being read through.
        let chase = self
            .chases
            .iter()
            .position(|c| c.id == slot.reading.chase && c.path == path);
        match chase {
            Some(at) if done => drop(self.chases.remove(at)),
            Some(at) => self.advance(at, now),
            None => {}
        }
        self.retime(now);
    }

    /// Files a good answer under every key naming the same repo.
    fn hold(&mut self, path: &str, slot: &Slot, mut marks: Vec<PrMark>, now: i64) {
        // Asked before a write, so it cannot describe it. That write's own read follows.
        if self.outdated(path, slot.started) {
            return;
        }
        let mut seen = HashSet::new();
        marks.retain(|pr| seen.insert(pr.number));
        let held = self.key(path);
        if let Some(repo) = marks_repo(&marks) {
            held.repo = Some(repo);
        }
        if let Some(slug) = marks.first().and_then(|pr| pr_repo_slug(&pr.url)) {
            held.slug = Some(slug);
        }
        for key in self.sharing(path) {
            let outdated = self.outdated(&key, slot.started);
            let held = self.key(&key);
            held.failures = None;
            let mut drawn = held.error.take().is_some();
            // Keys are read through different machines, so answers can land out of order.
            if !outdated && slot.started >= held.answered {
                held.answered = slot.started;
                let mut next = marks.clone();
                if !slot.listing {
                    carry_listings(&mut next, held.marks.as_deref().unwrap_or_default());
                }
                let picked = picks(&next);
                let mut moved = Vec::new();
                if let Some(before) = &held.marks {
                    let branches: BTreeSet<_> = held.picks.keys().chain(picked.keys()).collect();
                    let same = |b: &str| {
                        let (was, is) = (held.picks.get(b), picked.get(b));
                        same_mark(was.map(|i| &before[*i]), is.map(|i| &next[*i]))
                    };
                    let told = branches
                        .into_iter()
                        .filter(|b| slot.reading.except.as_ref() != Some(b) && !same(b));
                    moved.extend(told.cloned());
                }
                drawn |= held.marks.as_deref().is_none_or(|before| !same_marks(before, &next));
                (held.marks, held.picks) = (Some(next), picked);
                if slot.listing {
                    held.listed_at = Some(slot.asked);
                }
                (held.fetched_at, held.asked_at) = (Some(now), Some(slot.asked));
                self.moved.extend(moved.into_iter().map(|branch| (key.clone(), branch)));
            }
            self.version += drawn as u64;
        }
    }

    /// Reads what wants reading of `only`, or of everything on screen. Unforced,
    /// that is what is not fresh. Answers the load's id.
    fn load(&mut self, force: bool, only: Option<Vec<String>>, except: Option<String>, now: i64) -> u64 {
        let (mut stale, mut deferred) = (Vec::new(), Vec::new());
        for path in only.unwrap_or_else(|| self.paths.clone()) {
            if let Some(running) = self.slots.get(&path) {
                // Standing down is safe only behind a read that can answer for this one.
                let wants_listing = self.lists(&path) && !running.listing;
                if force || self.outdated(&path, running.started) || wants_listing {
                    deferred.push(path);
                }
            } else if force || self.age(&path, now) >= FRESH || self.lacks_listing(&path, now) {
                stale.push(path);
            }
        }
        let load = self.next_id();
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for path in stale.into_iter().chain(deferred) {
            let repo = self.repo_of(&path).unwrap_or(&path).to_string();
            match groups.iter_mut().find(|(r, _)| *r == repo) {
                Some((_, paths)) if paths.contains(&path) => {}
                Some((_, paths)) => paths.push(path),
                None => groups.push((repo, vec![path])),
            }
        }
        for (_, mut paths) in groups {
            // The key failing least first, since another may sit on a stopped machine.
            paths.sort_by_key(|p| self.held.get(p).and_then(|h| h.failures).map_or(0, |f| f.0));
            let id = self.next_id();
            self.chases.push(Chase {
                id,
                load,
                path: String::new(),
                next: paths.into(),
                deadline: now,
                except: except.clone(),
            });
            self.advance(self.chases.len() - 1, now);
        }
        load
    }

    /// Moves a chase on to its next key, or ends it where there is none.
    fn advance(&mut self, at: usize, now: i64) {
        let chase = &mut self.chases[at];
        let Some(path) = chase.next.pop_front() else {
            self.chases.remove(at);
            return;
        };
        (chase.path, chase.deadline) = (path.clone(), now + ATTEMPT);
        let reading = Reading {
            chase: chase.id,
            except: chase.except.clone(),
        };
        // Queued, never dropped: a forced read knows something the one out does not.
        match self.slots.get_mut(&path) {
            Some(slot) => slot.waiting.push_back(reading),
            None => self.start(&path, reading, VecDeque::new(), now),
        }
    }

    fn start(&mut self, path: &str, reading: Reading, waiting: VecDeque<Reading>, now: i64) {
        // Taken after any wait: a write landing during it is one this read has seen.
        self.clock += 1;
        let slot = Slot {
            id: self.next_id(),
            started: self.clock,
            listing: self.lists(path),
            asked: now,
            deadline: now + CALL,
            reading,
            waiting,
        };
        self.asks.push(Ask {
            id: slot.id,
            cwd: path.into(),
            listing: slot.listing,
        });
        self.slots.insert(path.into(), slot);
    }

    fn retime(&mut self, now: i64) {
        let when = |on: bool, paths: Vec<String>| if on { paths.join("\n") } else { String::new() };
        let open = when(self.focused, self.open_repos());
        let away = when(!self.focused, self.away_repos());
        let owed = self.owed().join("\n");
        self.open_poll.set(open, OPEN_POLL, now);
        self.away_poll.set(away, BACKGROUND_POLL, now);
        self.retry.set(owed, RETRY_TICK, now);
    }

    /// The repos on screen marked with an open pull request, the only thing here
    /// that changes by itself.
    fn open_repos(&self) -> Vec<String> {
        let open = |held: &Held| {
            let marks = held.marks.as_deref().unwrap_or_default();
            held.picks.values().any(|i| marks[*i].state == PrMarkState::Open)
        };
        self.paths
            .iter()
            .filter(|p| self.held.get(*p).is_some_and(open))
            .cloned()
            .collect()
    }

    fn away_repos(&self) -> Vec<String> {
        let mut open = self.open_repos();
        open.retain(|p| self.watch.background.contains(p));
        open
    }

    /// The repos whose last read failed. Nothing else may ever read one again,
    /// since the poll reads only repos holding an open pull request.
    fn owed(&self) -> Vec<String> {
        let failed = |p: &&String| self.held.get(*p).is_some_and(|h| h.failures.is_some());
        self.paths
            .iter()
            .filter(failed)
            .filter(|p| self.focused || self.watch.background.contains(p))
            .cloned()
            .collect()
    }

    fn key(&mut self, path: &str) -> &mut Held {
        self.held.entry(path.into()).or_default()
    }

    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    fn age(&self, path: &str, now: i64) -> i64 {
        let fetched = self.held.get(path).and_then(|h| h.fetched_at);
        fetched.map_or(i64::MAX, |at| now - at)
    }

    /// `path` and every key known to name the same repo.
    fn sharing(&self, path: &str) -> Vec<String> {
        let repo = self.repo_of(path);
        let same = |(key, held): (&String, &Held)| {
            (repo.is_some() && held.repo.as_deref() == repo && key != path).then(|| key.clone())
        };
        std::iter::once(path.to_string())
            .chain(self.held.iter().filter_map(same))
            .collect()
    }

    fn outdated(&self, key: &str, started: u64) -> bool {
        let changed = self.held.get(key).map_or(0, |h| h.changed);
        started < self.all_changed.max(changed)
    }

    fn lists(&self, path: &str) -> bool {
        self.sharing(path).iter().any(|key| self.listed.contains(key))
    }

    /// Whether the page lists `path` and its open rows have no title, or an old one.
    fn lacks_listing(&self, path: &str, now: i64) -> bool {
        let Some(held) = self.held.get(path).filter(|_| self.listed.contains(path)) else {
            return false;
        };
        let old = held.listed_at.is_none_or(|at| now - at >= FRESH);
        let marks = held.marks.iter().flatten();
        marks
            .filter(|pr| pr.state == PrMarkState::Open)
            .any(|pr| old || pr.listing.is_none())
    }

    /// The pull request a branch is marked with.
    pub fn pr_for(&self, repo: &str, branch: Option<&str>) -> Option<&PrMark> {
        self.kept(repo, branch).flatten()
    }

    /// The same, telling "read, and there is none" from not having read.
    pub fn kept(&self, repo: &str, branch: Option<&str>) -> Option<Option<&PrMark>> {
        let held = self.held.get(repo)?;
        let marks = held.marks.as_ref()?;
        Some(branch.and_then(|b| held.picks.get(b)).map(|i| &marks[*i]))
    }

    /// One by number, which the branch's pick may not be. `Some(None)` where the
    /// read holds no such one: closed, or merged long ago.
    pub fn numbered(&self, repo: &str, number: u64) -> Option<Option<&PrMark>> {
        Some(self.all(repo)?.iter().find(|pr| pr.number == number))
    }

    /// Every one the last read held, open and merged.
    pub fn all(&self, repo: &str) -> Option<&[PrMark]> {
        self.held.get(repo)?.marks.as_deref()
    }

    pub fn repo_of(&self, key: &str) -> Option<&str> {
        self.held.get(key)?.repo.as_deref()
    }

    pub fn slug(&self, key: &str) -> Option<&str> {
        self.held.get(key)?.slug.as_deref()
    }

    pub fn error(&self, key: &str) -> Option<&PrUnavailable> {
        self.held.get(key)?.error.as_ref()
    }

    pub fn read_at(&self, key: &str) -> Option<i64> {
        self.held.get(key)?.asked_at
    }

    /// Open ones in `key` for the `#` menu, newest activity first.
    pub fn mentions(&self, key: &str) -> Mentions<'_> {
        let error = self.error(key);
        let open = self
            .all(key)
            .map(|all| all.iter().filter(|pr| pr.state == PrMarkState::Open));
        let mut prs: Vec<_> = open.into_iter().flatten().collect();
        // A read made before the menu asked carries no titles, so it is no answer yet.
        if self.all(key).is_none() || prs.iter().any(|pr| pr.listing.is_none()) {
            return Mentions {
                prs: Vec::new(),
                loading: error.is_none(),
                error,
            };
        }
        let updated = |pr: &PrMark| pr.listing.as_ref().map(|l| l.updated_at.clone());
        prs.sort_by_key(|pr| std::cmp::Reverse(updated(pr)));
        Mentions {
            prs,
            loading: false,
            error,
        }
    }
}

/// The one mark each branch draws, as a place in `marks`.
fn picks(marks: &[PrMark]) -> HashMap<String, usize> {
    let mut by_branch: HashMap<&str, Vec<&PrMark>> = HashMap::new();
    for pr in marks {
        by_branch.entry(&pr.head_ref_name).or_default().push(pr);
    }
    let at = |pick: &PrMark| marks.iter().position(|pr| pr.number == pick.number);
    by_branch
        .into_iter()
        .filter_map(|(branch, prs)| Some((branch.to_string(), at(pick_pr_mark(prs)?)?)))
        .collect()
}

/// Keeps each open one's listing where this read asked for none: dropping it
/// left the page blank on return until a read landed.
fn carry_listings(marks: &mut [PrMark], before: &[PrMark]) {
    let bare = marks
        .iter_mut()
        .filter(|pr| pr.state == PrMarkState::Open && pr.listing.is_none());
    for pr in bare {
        let was = before.iter().find(|b| b.number == pr.number);
        pr.listing = was.and_then(|b| b.listing.clone());
    }
}

/// On every field, unlike [`same_mark`]. The core's own types compare no other way.
fn same_marks(a: &[PrMark], b: &[PrMark]) -> bool {
    a.len() == b.len() && serde_json::to_vec(a).ok() == serde_json::to_vec(b).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "/a/app";
    const B: &str = "dray://box/b/app";

    fn mark(number: u64, branch: &str) -> PrMark {
        PrMark {
            number,
            url: format!("https://github.com/acme/app/pull/{number}"),
            head_ref_name: branch.into(),
            head_oid: None,
            is_draft: false,
            state: PrMarkState::Open,
            checks_state: PrChecksState::Clear,
            check_count: None,
            mergeable: Some("MERGEABLE".into()),
            merge_state_status: Some("CLEAN".into()),
            review_decision: None,
            listing: None,
            squash_on_merge: None,
        }
    }

    fn merged(number: u64, branch: &str) -> PrMark {
        PrMark {
            state: PrMarkState::Merged,
            ..mark(number, branch)
        }
    }

    fn titled(number: u64, updated: &str) -> PrMark {
        PrMark {
            listing: Some(PrListing {
                title: "t".into(),
                author: "ada".into(),
                author_avatar: None,
                updated_at: updated.into(),
                additions: 0,
                deletions: 0,
                comment_count: 0,
                is_cross_repository: false,
                viewer_did_author: true,
                review_requested: false,
            }),
            ..mark(number, &format!("b{number}"))
        }
    }

    fn watching(paths: &[&str]) -> Marks {
        let mut m = Marks::default();
        m.watch(on(paths), 0);
        m
    }

    fn on(paths: &[&str]) -> Watch {
        Watch {
            paths: paths.iter().map(|p| p.to_string()).collect(),
            ..Watch::default()
        }
    }

    fn one(m: &mut Marks) -> Ask {
        let mut asks = m.take_asks();
        assert_eq!(asks.len(), 1, "{asks:?}");
        asks.remove(0)
    }

    /// `paths` read in turn, each answering `marks`.
    fn read(paths: &[&str], marks: &[PrMark]) -> Marks {
        let mut m = watching(paths);
        for ask in m.take_asks() {
            m.land(ask.id, Ok(marks.to_vec()), 0);
        }
        m.take_moved();
        m
    }

    fn slow() -> PrUnavailable {
        PrUnavailable::Other("rate limited".into())
    }

    fn number(m: &Marks, path: &str, branch: &str) -> Option<u64> {
        m.pr_for(path, Some(branch)).map(|pr| pr.number)
    }

    #[test]
    fn a_branch_draws_its_pick_and_a_number_finds_any() {
        let m = read(&[A], &[merged(4, "x"), mark(9, "x"), merged(2, "y")]);
        assert_eq!(number(&m, A, "x"), Some(9));
        assert_eq!(number(&m, A, "y"), Some(2));
        assert_eq!(m.numbered(A, 4).unwrap().unwrap().number, 4);
        assert!(m.numbered(A, 5).unwrap().is_none());
        assert!(m.numbered(B, 4).is_none());
        assert!(m.kept(A, Some("z")).unwrap().is_none());
        assert!(m.kept(A, None).unwrap().is_none());
        assert!(m.kept(B, Some("x")).is_none());
        assert_eq!(m.repo_of(A), Some("github.com/acme/app"));
        assert_eq!(m.slug(A), Some("acme/app"));
    }

    #[test]
    fn a_change_of_repos_reads_only_what_is_not_fresh() {
        let mut m = read(&[A], &[]);
        m.watch(on(&[A, "/c"]), 10);
        assert_eq!(one(&mut m).cwd, "/c");
        m.watch(on(&["/c", A]), 20);
        assert!(m.take_asks().is_empty(), "the same set in another order");
        m.watch(on(&["/c"]), 30);
        m.watch(on(&[A, "/c"]), FRESH);
        assert_eq!(one(&mut m).cwd, A);
    }

    #[test]
    fn polls_only_repos_holding_an_open_one() {
        let mut m = watching(&[A, "/c"]);
        let asks = m.take_asks();
        m.land(asks[0].id, Ok(vec![mark(1, "x")]), 100);
        m.land(asks[1].id, Ok(vec![]), 100);
        assert_eq!(m.due(), Some(100 + OPEN_POLL));
        m.tick(100 + OPEN_POLL);
        let ask = one(&mut m);
        assert_eq!(ask.cwd, A);
        m.land(ask.id, Ok(vec![merged(1, "x")]), 40_000);
        assert_eq!(m.due(), None, "nothing left that moves by itself");
    }

    #[test]
    fn rests_while_the_window_is_away_bar_the_background_repos() {
        let mut m = Marks::default();
        let background = vec!["/c".to_string()];
        m.watch(
            Watch {
                background,
                ..on(&[A, "/c"])
            },
            0,
        );
        for ask in m.take_asks() {
            // Two repos, or the first's answer would stand for both.
            let url = format!("https://github.com/acme/{}/pull/1", ask.cwd.len());
            m.land(ask.id, Ok(vec![PrMark { url, ..mark(1, "x") }]), 0);
        }
        m.focus(false, 10_000);
        assert_eq!(m.due(), Some(10_000 + BACKGROUND_POLL));
        m.tick(10_000 + BACKGROUND_POLL);
        let ask = one(&mut m);
        assert_eq!(ask.cwd, "/c");
        m.land(ask.id, Ok(vec![]), 310_000);

        m.focus(true, 320_000);
        assert_eq!(one(&mut m).cwd, A, "what the pause let go stale");
        m.focus(false, 320_001);
        m.focus(true, 320_002);
        assert!(m.take_asks().iter().all(|a| a.cwd == A));
    }

    #[test]
    fn a_short_trip_away_reads_nothing_on_return() {
        let mut m = read(&[A], &[mark(1, "x")]);
        m.focus(false, 1_000);
        m.focus(true, OPEN_POLL - 1);
        assert!(m.take_asks().is_empty());
        assert_eq!(m.due(), Some(2 * OPEN_POLL - 1));
    }

    #[test]
    fn one_repo_checked_out_twice_is_read_once_and_answers_both() {
        let mut m = read(&[A, B], &[mark(1, "x")]);
        m.refresh(1);
        let ask = one(&mut m);
        m.land(ask.id, Ok(vec![merged(1, "x")]), 2);
        for path in [A, B] {
            assert_eq!(m.pr_for(path, Some("x")).unwrap().state, PrMarkState::Merged);
        }
        let moved = m.take_moved();
        assert_eq!(moved.len(), 2);
        assert!(moved.contains(&(B.into(), "x".into())));
    }

    #[test]
    fn a_key_that_fails_or_hangs_hands_over_to_the_next() {
        let mut m = read(&[A, B], &[mark(1, "x")]);
        m.refresh(1_000);
        let first = one(&mut m);
        m.land(first.id, Err(slow()), 1_100);
        let second = one(&mut m);
        assert_ne!(first.cwd, second.cwd);
        m.land(second.id, Ok(vec![mark(2, "x")]), 1_200);
        assert_eq!(number(&m, &first.cwd, "x"), Some(2));
        assert!(m.error(&first.cwd).is_none(), "the sibling's answer is its own");

        m.refresh(2_000);
        let hung = one(&mut m);
        m.tick(2_000 + ATTEMPT);
        let next = one(&mut m);
        m.land(next.id, Ok(vec![mark(3, "x")]), 23_000);
        assert_eq!(number(&m, A, "x"), Some(3));
        m.land(hung.id, Ok(vec![mark(2, "x")]), 24_000);
        assert_eq!(number(&m, A, "x"), Some(3), "asked before the newer answer");
    }

    #[test]
    fn a_late_answer_nothing_beat_is_still_drawn() {
        let mut m = watching(&[A]);
        let ask = one(&mut m);
        m.tick(ATTEMPT);
        assert!(m.take_asks().is_empty());
        m.land(ask.id, Ok(vec![mark(1, "x")]), ATTEMPT + 5);
        assert_eq!(number(&m, A, "x"), Some(1));
    }

    #[test]
    fn a_read_out_for_a_minute_counts_as_failed() {
        let mut m = watching(&[A]);
        let ask = one(&mut m);
        m.tick(CALL);
        assert_eq!(
            m.error(A),
            Some(&PrUnavailable::Other("Error: gh took too long to answer".into()))
        );
        m.land(ask.id, Ok(vec![mark(1, "x")]), CALL + 1);
        assert_eq!(number(&m, A, "x"), None);
        m.tick(CALL + RETRY_TICK);
        assert_eq!(one(&mut m).cwd, A);
    }

    #[test]
    fn a_failure_changes_nothing_and_is_tried_again_ever_later() {
        let mut m = read(&[A], &[merged(1, "x")]);
        m.refresh(1_000);
        let ask = one(&mut m);
        m.land(ask.id, Err(slow()), 1_000);
        assert_eq!(number(&m, A, "x"), Some(1));
        assert_eq!(m.error(A), Some(&slow()));
        m.tick(16_000);
        let ask = one(&mut m);
        m.land(ask.id, Err(slow()), 16_000);
        m.tick(31_000);
        assert!(m.take_asks().is_empty(), "twice failed waits 30s");
        m.tick(46_000);
        let ask = one(&mut m);
        m.land(ask.id, Ok(vec![merged(1, "x")]), 46_000);
        assert!(m.error(A).is_none() && m.due().is_none());
    }

    #[test]
    fn a_failure_no_retry_mends_is_left_alone() {
        let mut m = watching(&[A]);
        let ask = one(&mut m);
        m.land(ask.id, Err(PrUnavailable::NoCli), 0);
        assert_eq!(m.error(A), Some(&PrUnavailable::NoCli));
        assert_eq!(m.due(), None);
    }

    #[test]
    fn a_read_asked_before_a_merge_cannot_undo_it() {
        let mut m = read(&[A], &[mark(1, "x")]);
        m.refresh(10);
        let before = one(&mut m);
        m.mark_merged(A, 1, 20);
        assert_eq!(m.take_moved(), [(A.to_string(), "x".to_string())]);
        m.refresh_after_write(20);
        assert!(m.take_asks().is_empty(), "queued behind the one out");
        m.land(before.id, Ok(vec![mark(1, "x")]), 30);
        assert_eq!(m.pr_for(A, Some("x")).unwrap().state, PrMarkState::Merged);
        let after = one(&mut m);
        m.land(after.id, Ok(vec![merged(1, "x")]), 40);
        assert!(m.take_moved().is_empty(), "already told");
    }

    #[test]
    fn two_forced_reads_behind_one_go_one_at_a_time() {
        let mut m = watching(&[A]);
        let first = one(&mut m);
        m.refresh(1);
        m.refresh(2);
        m.land(first.id, Ok(vec![]), 3);
        let second = one(&mut m);
        m.land(second.id, Ok(vec![]), 4);
        let third = one(&mut m);
        m.land(third.id, Ok(vec![]), 5);
        assert!(m.take_asks().is_empty() && m.due().is_none());
    }

    #[test]
    fn a_write_leaves_repos_off_screen_due() {
        let mut m = read(&[A], &[mark(1, "x")]);
        m.watch(on(&["/c"]), 1);
        let ask = one(&mut m);
        m.land(ask.id, Ok(vec![]), 1);
        m.refresh_after_write(2);
        assert_eq!(one(&mut m).cwd, "/c");
        m.watch(on(&[A]), 3);
        assert_eq!(one(&mut m).cwd, A);
    }

    #[test]
    fn an_agents_report_reads_its_repo_alone() {
        let mut m = watching(&[A, "/c"]);
        for ask in m.take_asks() {
            m.land(ask.id, Ok(vec![]), 0);
        }
        m.refresh_repo("/c", 1);
        let ask = one(&mut m);
        assert_eq!(ask.cwd, "/c");
        m.land(ask.id, Ok(vec![]), 1);
        m.refresh_repo("/off-screen", 2);
        assert!(m.take_asks().is_empty());
        m.watch(on(&[A, "/c", "/off-screen"]), 3);
        assert_eq!(one(&mut m).cwd, "/off-screen");
    }

    #[test]
    fn a_ticket_is_out_until_every_repo_is_settled() {
        let mut m = watching(&[A, "/c"]);
        for ask in m.take_asks() {
            m.land(ask.id, Ok(vec![]), 0);
        }
        let ticket = m.refresh_repos(vec![A.into(), "/c".into()], 1);
        let asks = m.take_asks();
        m.land(asks[0].id, Ok(vec![]), 2);
        assert!(m.refreshing(ticket));
        m.land(asks[1].id, Err(slow()), 3);
        assert!(!m.refreshing(ticket));
    }

    #[test]
    fn a_machine_back_is_read_at_once() {
        let mut m = watching(&[A, B]);
        for ask in m.take_asks() {
            m.land(ask.id, Err(slow()), 0);
        }
        m.server_back("box", 100);
        assert_eq!(one(&mut m).cwd, B);
        m.server_back("elsewhere", 100);
        assert!(m.take_asks().is_empty());
    }

    #[test]
    fn the_page_reads_titles_and_a_plain_read_keeps_them() {
        let mut m = read(&[A], &[mark(1, "b1")]);
        let listed = vec![A.to_string()];
        m.watch(Watch { listed, ..on(&[A]) }, 1);
        let ask = one(&mut m);
        assert!(ask.listing);
        m.land(ask.id, Ok(vec![titled(1, "1")]), 2);
        m.watch(on(&[A]), 3);
        m.refresh(4);
        let ask = one(&mut m);
        assert!(!ask.listing);
        m.land(ask.id, Ok(vec![mark(1, "b1")]), 5);
        assert!(m.all(A).unwrap()[0].listing.is_some());
    }

    #[test]
    fn a_read_out_without_titles_is_followed_by_one_with() {
        let mut m = watching(&[A]);
        let plain = one(&mut m);
        m.mention(A, 1);
        assert!(m.take_asks().is_empty());
        m.land(plain.id, Ok(vec![mark(1, "b1")]), 2);
        assert!(m.mentions(A).loading && m.mentions(A).prs.is_empty());
        let ask = one(&mut m);
        assert!(ask.listing);
        m.land(ask.id, Ok(vec![titled(1, "1"), titled(2, "3"), merged(4, "z")]), 3);
        let listed: Vec<_> = m.mentions(A).prs.iter().map(|pr| pr.number).collect();
        assert_eq!(listed, [2, 1]);
        assert!(!m.mentions(A).loading);
    }

    #[test]
    fn a_menu_shutting_leaves_the_one_opened_since() {
        let mut m = watching(&[]);
        m.mention(A, 0);
        m.mention(B, 1);
        m.unmention(A, 2);
        assert_eq!(m.mention.as_deref(), Some(B));
        m.unmention(B, 3);
        assert!(m.mention.is_none() && m.paths.is_empty());
    }

    #[test]
    fn a_menu_that_could_not_read_says_why() {
        let mut m = Marks::default();
        m.mention(&slug_key("acme/app"), 0);
        let ask = one(&mut m);
        assert_eq!(ask.cwd, "github:acme/app");
        m.land(ask.id, Err(PrUnavailable::NotAuthenticated), 0);
        let read = m.mentions("github:acme/app");
        assert!(!read.loading && read.error == Some(&PrUnavailable::NotAuthenticated));
    }

    fn whole(number: u64, state: &str) -> PullRequest {
        serde_json::from_value(serde_json::json!({
            "number": number, "title": "t", "url": "u", "state": state, "isDraft": false,
            "author": "ada", "baseRefName": "main", "headRefName": "x", "headRefExists": true,
            "isCrossRepository": false, "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN",
            "reviewDecision": null, "checks": [], "comments": [], "additions": 0, "deletions": 0,
            "changedFiles": 0, "updatedAt": "2026-01-01T00:00:00Z",
        }))
        .unwrap()
    }

    #[test]
    fn a_panel_that_disagrees_has_its_repo_read_without_an_echo() {
        let tree = format!("{A}/.claude/worktrees/x");
        let mut m = read(&[A], &[mark(1, "x"), mark(2, "y")]);
        m.panel_read(&tree, "x", &[whole(1, "OPEN")], 1);
        assert!(m.take_asks().is_empty());
        m.panel_read(&tree, "x", &[whole(1, "MERGED")], 1);
        let ask = one(&mut m);
        assert_eq!(ask.cwd, A);
        m.land(ask.id, Ok(vec![merged(1, "x"), merged(2, "y")]), 2);
        assert_eq!(m.take_moved(), [(A.to_string(), "y".to_string())]);
        m.panel_read("/elsewhere", "x", &[], 3);
        assert!(m.take_asks().is_empty());
    }

    #[test]
    fn the_version_moves_only_with_what_is_drawn() {
        let mut m = read(&[A], &[mark(1, "x")]);
        let was = m.version();
        for (answer, moves) in [(mark(1, "x"), false), (merged(1, "x"), true)] {
            m.refresh(1);
            let ask = one(&mut m);
            m.land(ask.id, Ok(vec![answer]), 2);
            assert_eq!(m.version() > was, moves);
        }
    }
}
