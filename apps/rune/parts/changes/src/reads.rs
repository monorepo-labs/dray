//! Every read behind the two screens, and what they remember of the answers
//! (`hooks/useChanges.ts`, `useRepo.ts`, `useOlderWrites.ts`).
//!
//! React runs these from effects. Here a screen draws an element whose key is
//! the effect's dependencies (`fx` in lib.rs), and its mount calls `sync`.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use rune::Tx;
use serde::de::DeserializeOwned;
use ui_base::dray_core::store::SessionPage;
use ui_base::{App, Reply, error_text, json};
use ui_code::diff::{self, DiffMode, DiffState};

use crate::changes::{Range, writing_turns};
use crate::commit::reconcile_log;
use crate::data::{ChangeSet, ChangedFile, Commit, FileVersions};
use crate::state;

/// One entry per turn read with the panel open; the newest few cover reopening.
const CHANGE_SET_LIMIT: usize = 12;
/// File contents are budgeted by size: a cap on their number evicted a large
/// turn's own rows while they were on screen.
const FILE_BYTES_BUDGET: usize = 32 << 20;
/// A turn's events come in bursts. Only refreshes wait this out.
const REFRESH_DEBOUNCE: Duration = Duration::from_millis(300);
/// While a turn runs, one read of the working tree per this long: each is five
/// `git` spawns and a `git add -A` over the whole tree.
pub const LIVE_REFRESH_GAP: Duration = Duration::from_secs(15);
/// One page of history.
const LOG_PAGE: usize = 50;
/// Pages read back for a turn that wrote before giving up: 256 turns.
const OLDER_PAGES: usize = 16;
const OLDER_TURNS: u32 = 16;
const OLDER_RETRY_MAX: Duration = Duration::from_secs(30);
const OLDER_ANSWERS: usize = 64;

/// Which of a session's ranges a read is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// The panel's newest turn.
    Panel,
    /// The turn before it, which the panel shows while that one is empty.
    Previous,
    /// The Diff view's uncommitted changes.
    Working,
    /// The Diff view's open commit.
    Commit,
}

/// What a range is asked for with.
#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub struct Want {
    pub cwd: String,
    pub baseline: Option<String>,
    /// The closing snapshot, or `None` for the working tree as it stands.
    pub head: Option<String>,
    /// Moves whenever the agent may have written something.
    pub revision: String,
    pub active: bool,
    pub busy: bool,
}

impl Want {
    /// NUL parts them: it is the one byte a path cannot hold.
    fn key(&self) -> Option<String> {
        let baseline = self.baseline.as_ref()?;
        let head = self.head.as_deref().unwrap_or("live");
        Some(format!("{}\0{baseline}\0{head}", self.cwd))
    }

    fn live_key(&self) -> Option<String> {
        let live = Want {
            head: None,
            ..self.clone()
        };
        live.key()
    }
}

/// A range on screen and the read behind it.
#[derive(Default)]
pub struct RangeRead {
    want: Want,
    key: Option<String>,
    /// Stays up while the next read is out, so a refresh never starts over.
    pub changes: Option<Rc<ChangeSet>>,
    pub error: Option<String>,
    pub loading: bool,
    /// The newest request. Only it may commit: the last to arrive is not the
    /// last to have looked at the tree.
    issued: u64,
    in_flight: bool,
    last_read: Option<Instant>,
    /// The key and revision last read for. While they stand, nothing that could
    /// move the answer has happened.
    read_for: Option<(String, String)>,
    timer: Timer,
}

impl RangeRead {
    pub fn is_empty(&self) -> bool {
        self.changes.as_ref().is_some_and(|c| c.files.is_empty())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LogKind {
    Branch,
    History,
}

impl LogKind {
    fn command(self) -> &'static str {
        match self {
            LogKind::Branch => "log_branch_commits",
            LogKind::History => "log_commits",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            LogKind::Branch => "changes/branch",
            LogKind::History => "changes/history",
        }
    }
}

/// A commit list, a page at a time.
#[derive(Default)]
pub struct LogRead {
    polled: Polled,
    pub commits: Rc<Vec<Commit>>,
    pub error: Option<String>,
    pub loading: bool,
    /// Whether a read has ever come back. Until one has, an empty list says
    /// "not asked yet" rather than "no commits".
    pub settled: bool,
    pub has_more: bool,
    paging: bool,
}

/// The tree HEAD points at.
#[derive(Default)]
pub struct HeadRead {
    polled: Polled,
    pub tree: Option<String>,
    pub settled: bool,
}

/// A read made at once the first time and behind the debounce after.
#[derive(Default)]
struct Polled {
    cwd: String,
    started: bool,
    issued: u64,
    timer: Timer,
}

/// One file as a diff wants it.
#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub struct FileWant {
    pub cwd: String,
    pub base: String,
    pub head: String,
    pub path: String,
    pub old_path: Option<String>,
    pub enabled: bool,
}

impl FileWant {
    pub fn new(cwd: &str, set: &ChangeSet, file: &ChangedFile) -> FileWant {
        FileWant {
            cwd: cwd.into(),
            base: set.base.clone(),
            head: set.head.clone(),
            path: file.path.clone(),
            old_path: file.old_path.clone(),
            enabled: !file.binary,
        }
    }

    fn key(&self) -> String {
        format!("{}\0{}\0{}", self.base, self.head, self.path)
    }
}

/// One file's two sides on screen, and the diff drawn from them.
#[derive(Default)]
pub struct FileRead {
    key: String,
    pub versions: Option<Rc<FileVersions>>,
    pub error: Option<String>,
    pub diff: Option<DiffState>,
    /// Tells this diff from every other one drawn: see `panel::diff_view`.
    pub made: u64,
    /// Moves whenever the view changes the diff: a line selected, a fold opened.
    pub touched: u64,
    split: bool,
    /// Where the reader left it, for a pane that comes back.
    pub scroll: Rc<Cell<f32>>,
    /// The read that is out, or 0.
    issued: u64,
}

impl FileRead {
    /// What everything drawn of the diff follows from.
    pub fn version(&self) -> (u64, u64, u64) {
        (self.made, self.touched, self.diff.as_ref().map_or(0, DiffState::rev))
    }
}

/// The read back for a turn that wrote above the held events.
#[derive(Default)]
struct Older {
    key: String,
    live: u64,
    tries: u32,
    timer: Timer,
}

/// Where a file's diff is drawn: the session, and the panel row's path or
/// `None` for the Diff view's pane.
pub type Spot = (String, Option<String>);

#[derive(Default)]
pub struct Reads {
    /// Least recently written first, as are the other caches here.
    change_sets: Vec<(String, Rc<ChangeSet>)>,
    versions: Vec<(String, Rc<FileVersions>)>,
    version_bytes: usize,
    older_found: Vec<(String, Rc<Vec<Range>>)>,
    pub ranges: HashMap<(String, Slot), RangeRead>,
    pub logs: HashMap<(String, LogKind), LogRead>,
    pub heads: HashMap<String, HeadRead>,
    pub files: HashMap<Spot, FileRead>,
    older: HashMap<String, Older>,
    /// Numbers requests and timers, so a late one is known for what it is.
    last: u64,
}

impl Reads {
    pub fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    fn change_set(&self, key: &str) -> Option<Rc<ChangeSet>> {
        find(&self.change_sets, key)
    }

    fn remember_change_set(&mut self, key: String, set: Rc<ChangeSet>) {
        self.change_sets.retain(|(k, _)| *k != key);
        self.change_sets.push((key, set));
        let over = self.change_sets.len().saturating_sub(CHANGE_SET_LIMIT);
        self.change_sets.drain(..over);
    }

    fn remember_versions(&mut self, key: String, versions: Rc<FileVersions>) {
        self.version_bytes += size_of(&versions);
        if let Some(at) = self.versions.iter().position(|(k, _)| *k == key) {
            self.version_bytes -= size_of(&self.versions.remove(at).1);
        }
        self.versions.push((key, versions));
        // One entry over the budget by itself is kept: it is what is being read.
        while self.version_bytes > FILE_BYTES_BUDGET && self.versions.len() > 1 {
            self.version_bytes -= size_of(&self.versions.remove(0).1);
        }
    }

    /// What was found above `id`'s held events, for this place in the log.
    pub fn older(&self, key: &str) -> Option<Rc<Vec<Range>>> {
        find(&self.older_found, key)
    }

    /// The session's screen is gone from view: nothing of it reads until it is
    /// back, and then everything live does.
    pub fn hide(&mut self, id: &str, slots: &[Slot]) {
        for slot in slots {
            if let Some(r) = self.ranges.get_mut(&(id.into(), *slot)) {
                r.read_for = None;
                r.timer = Timer::default();
            }
        }
        if slots.contains(&Slot::Working) {
            for kind in [LogKind::Branch, LogKind::History] {
                if let Some(log) = self.logs.get_mut(&(id.into(), kind)) {
                    log.polled.timer = Timer::default();
                }
            }
            if let Some(head) = self.heads.get_mut(id) {
                head.polled.timer = Timer::default();
            }
        }
        if slots.contains(&Slot::Panel) {
            self.older.remove(id);
        }
    }

    /// Lets go of the panel's files that its list no longer has.
    pub fn keep_files(&mut self, id: &str, paths: &[String]) {
        self.files
            .retain(|(of, path), _| of != id || path.as_ref().is_none_or(|p| paths.contains(p)));
    }

    /// Lets go of every session but those `keep` answers for.
    pub fn keep(&mut self, keep: impl Fn(&str) -> bool) {
        self.ranges.retain(|(id, _), _| keep(id));
        self.logs.retain(|(id, _), _| keep(id));
        self.heads.retain(|id, _| keep(id));
        self.files.retain(|(id, _), _| keep(id));
        self.older.retain(|id, _| keep(id));
    }
}

fn find<T>(list: &[(String, Rc<T>)], key: &str) -> Option<Rc<T>> {
    list.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn size_of(v: &FileVersions) -> usize {
    let len = |side: &Option<String>| side.as_ref().map_or(0, String::len);
    len(&v.old_text) + len(&v.new_text) + 1
}

fn parse<T: DeserializeOwned>(reply: Reply) -> Result<T, String> {
    reply
        .map_err(|e| error_text(&e))
        .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
}

/// A wait under way. Dropping it ends the wait, as `clearTimeout` does, so
/// whoever holds one never has two.
#[derive(Default)]
pub struct Timer {
    id: u64,
    _waiting: Option<Sender<()>>,
}

impl Timer {
    /// One that fired just before it was dropped still lands: this tells it.
    pub fn is(&self, id: u64) -> bool {
        self.id == id
    }
}

/// Runs `f` once `wait` is over, unless what this answers is dropped first. A
/// snapshot has no clock, so there it never does.
pub fn after(app: &App, id: u64, wait: Duration, f: impl FnOnce(&mut App, &mut Tx) + Send + 'static) -> Timer {
    let waiting = app.handle().map(|handle| {
        wait_out(wait, move || {
            handle.update(f);
        })
    });
    Timer { id, _waiting: waiting }
}

pub fn wait_out(wait: Duration, f: impl FnOnce() + Send + 'static) -> Sender<()> {
    let (waiting, dropped) = mpsc::channel();
    std::thread::spawn(move || {
        if dropped.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
            f();
        }
    });
    waiting
}

/// How long a live range waits before its next read.
pub fn wait_for(busy: bool, since_last: Option<Duration>) -> Duration {
    match since_last {
        Some(since) if busy => REFRESH_DEBOUNCE.max(LIVE_REFRESH_GAP.saturating_sub(since)),
        _ => REFRESH_DEBOUNCE,
    }
}

/// Brings a range in line with what its screen now wants, and reads it if
/// that, or something the agent did, calls for it.
pub fn sync_range(app: &mut App, id: &str, slot: Slot, want: Want) {
    let reads = &mut state(app).reads;
    let timer = reads.next();
    let (key, live_key) = (want.key(), want.live_key());
    let held = key.as_deref().and_then(|k| reads.change_set(k));
    // A frozen range not read yet starts from the live reading of its own turn.
    let seed = held
        .clone()
        .or_else(|| live_key.as_deref().and_then(|k| reads.change_set(k)));
    let r = reads.ranges.entry((id.into(), slot)).or_default();
    if r.key != key {
        // Same baseline, new key: the turn's own head froze, and its rows are
        // the right ones until the frozen read lands.
        let same = |c: &Rc<ChangeSet>| want.baseline.as_ref() == Some(&c.base);
        r.changes = seed.or_else(|| r.changes.take().filter(same));
        r.key = key.clone();
        r.error = None;
        r.loading = false;
        r.in_flight = false;
        r.issued = 0;
    }
    r.timer = Timer::default();
    r.want = want;
    let Some(key) = key.filter(|_| r.want.active) else {
        r.read_for = None;
        return;
    };
    let mark = (key, r.want.revision.clone());
    if held.is_none() && !r.in_flight {
        r.read_for = Some(mark);
        return read_range(app, id, slot);
    }
    // A frozen range never changes, so a cached answer is final.
    if r.want.head.is_some() || r.read_for.as_ref() == Some(&mark) {
        return;
    }
    let wait = wait_for(r.want.busy, r.last_read.map(|at| at.elapsed()));
    let at = (id.to_string(), slot);
    let of = at.clone();
    let waiting = after(app, timer, wait, move |app, _| {
        let Some(r) = state(app).reads.ranges.get_mut(&of) else {
            return;
        };
        if r.timer.is(timer) {
            r.read_for = Some(mark);
            read_range(app, &of.0, slot);
        }
    });
    if let Some(r) = state(app).reads.ranges.get_mut(&at) {
        r.timer = waiting;
    }
}

/// Reads a range now, whatever the debounce says: the refresh button.
pub fn read_range(app: &mut App, id: &str, slot: Slot) {
    let reads = &mut state(app).reads;
    let token = reads.next();
    let at = (id.to_string(), slot);
    let Some(r) = reads.ranges.get_mut(&at) else { return };
    let Some(key) = r.key.clone() else { return };
    r.issued = token;
    r.in_flight = true;
    r.loading = true;
    r.last_read = Some(Instant::now());
    let args = json!({ "cwd": r.want.cwd, "baseline": r.want.baseline, "head": r.want.head });
    app.call("changes_since", args, move |app, reply, _| {
        let reads = &mut state(app).reads;
        let Some(r) = reads.ranges.get_mut(&at).filter(|r| r.issued == token) else {
            return;
        };
        r.in_flight = false;
        r.loading = false;
        match parse::<ChangeSet>(reply) {
            Ok(next) => {
                r.error = None;
                // The diff is a function of its two trees: the same pair keeps
                // the object it had, and no row redraws.
                let held = r.changes.take().filter(|c| c.base == next.base && c.head == next.head);
                let set = held.unwrap_or_else(|| Rc::new(next));
                r.changes = Some(set.clone());
                reads.remember_change_set(key, set);
            }
            Err(e) => r.error = Some(e),
        }
    });
}

/// Loads one file's two sides into `spot` and builds their diff.
pub fn sync_file(app: &mut App, spot: Spot, want: FileWant) {
    let key = want.key();
    let reads = &mut state(app).reads;
    let (token, made) = (reads.next(), reads.next());
    let held = find(&reads.versions, &key);
    let file = reads.files.entry(spot.clone()).or_default();
    if file.key != key {
        *file = FileRead {
            key: key.clone(),
            split: file.split,
            ..FileRead::default()
        };
    }
    if !want.enabled {
        file.issued = 0;
        file.diff = None;
        return;
    }
    if held.is_some() || file.versions.is_some() {
        file.versions = held.or(file.versions.take());
        return build(file, &want.path, made);
    }
    if file.issued != 0 {
        return;
    }
    file.issued = token;
    let args = json!({
        "cwd": want.cwd, "base": want.base, "head": want.head,
        "path": want.path, "oldPath": want.old_path,
    });
    app.call("file_change", args, move |app, reply, _| {
        let reads = &mut state(app).reads;
        let made = reads.next();
        let landed = parse::<FileVersions>(reply).map(Rc::new);
        if let Ok(versions) = &landed {
            reads.remember_versions(key, versions.clone());
        }
        let Some(file) = reads.files.get_mut(&spot).filter(|f| f.issued == token) else {
            return;
        };
        file.issued = 0;
        match landed {
            Ok(versions) => {
                file.error = None;
                file.versions = Some(versions);
                build(file, &want.path, made);
            }
            Err(e) => file.error = Some(e),
        }
    });
}

/// One column or two. Drawing alone: the text already read, or on its way, is
/// the same.
pub fn set_split(app: &mut App, spot: Spot, split: bool) {
    let file = state(app).reads.files.entry(spot).or_default();
    file.split = split;
    if let Some(diff) = &mut file.diff {
        lay_out(diff, split);
    }
}

fn lay_out(diff: &mut DiffState, split: bool) {
    diff.set_mode(if split { DiffMode::Split } else { DiffMode::Unified });
    // Two columns scroll together only while their lines may run on.
    diff.set_wrap(!split);
}

/// A closed row: its diff goes, and what was read stays.
pub fn close_file(app: &mut App, spot: &Spot) {
    if let Some(file) = state(app).reads.files.get_mut(spot) {
        file.diff = None;
        file.issued = 0;
    }
}

fn build(file: &mut FileRead, path: &str, made: u64) {
    let Some(versions) = file.versions.clone().filter(|v| v.unreadable.is_none()) else {
        return;
    };
    let side = |text: &Option<String>| text.clone().unwrap_or_default();
    if file.diff.is_none() {
        file.made = made;
    }
    let diff = file
        .diff
        .get_or_insert_with(|| diff::state(path, &side(&versions.old_text), &side(&versions.new_text)));
    lay_out(diff, file.split);
}

/// Whether this is the first read of its directory, which waits for nothing:
/// there is nothing on screen to keep.
fn first(polled: &mut Polled) -> bool {
    polled.timer = Timer::default();
    !std::mem::replace(&mut polled.started, true)
}

/// Reads HEAD's tree, at once the first time.
pub fn sync_head(app: &mut App, id: &str, cwd: &str) {
    if cwd.is_empty() {
        return;
    }
    let reads = &mut state(app).reads;
    let timer = reads.next();
    let head = reads.heads.entry(id.into()).or_default();
    if head.polled.cwd != cwd {
        *head = HeadRead::default();
        head.polled.cwd = cwd.into();
    }
    if first(&mut head.polled) {
        return read_head(app, id);
    }
    let of = id.to_string();
    let waiting = after(app, timer, REFRESH_DEBOUNCE, move |app, _| {
        let head = state(app).reads.heads.get(&of);
        if head.is_some_and(|h| h.polled.timer.is(timer)) {
            read_head(app, &of);
        }
    });
    if let Some(head) = state(app).reads.heads.get_mut(id) {
        head.polled.timer = waiting;
    }
}

fn read_head(app: &mut App, id: &str) {
    let reads = &mut state(app).reads;
    let token = reads.next();
    let Some(head) = reads.heads.get_mut(id) else { return };
    head.polled.issued = token;
    let (id, args) = (id.to_string(), json!({ "cwd": head.polled.cwd }));
    app.call("head_tree", args, move |app, reply, _| {
        let head = state(app).reads.heads.get_mut(&id);
        if let Some(head) = head.filter(|h| h.polled.issued == token) {
            // No repository answers null, and a failure reads the same.
            head.tree = parse(reply).unwrap_or(None);
            head.settled = true;
        }
    });
}

/// Reads a commit list's first page, at once the first time.
pub fn sync_log(app: &mut App, id: &str, kind: LogKind, cwd: &str, active: bool) {
    let reads = &mut state(app).reads;
    let timer = reads.next();
    let log = reads.logs.entry((id.into(), kind)).or_default();
    if log.polled.cwd != cwd {
        *log = LogRead::default();
        log.polled.cwd = cwd.into();
    }
    if cwd.is_empty() || !active {
        log.polled.timer = Timer::default();
        return;
    }
    if first(&mut log.polled) {
        return read_log(app, id, kind);
    }
    let at = (id.to_string(), kind);
    let of = at.clone();
    let waiting = after(app, timer, REFRESH_DEBOUNCE, move |app, _| {
        let log = state(app).reads.logs.get(&of);
        if log.is_some_and(|l| l.polled.timer.is(timer)) {
            read_log(app, &of.0, kind);
        }
    });
    if let Some(log) = state(app).reads.logs.get_mut(&at) {
        log.polled.timer = waiting;
    }
}

fn read_log(app: &mut App, id: &str, kind: LogKind) {
    let reads = &mut state(app).reads;
    let token = reads.next();
    let at = (id.to_string(), kind);
    let Some(log) = reads.logs.get_mut(&at) else { return };
    log.polled.issued = token;
    log.loading = true;
    let args = json!({ "cwd": log.polled.cwd, "limit": LOG_PAGE, "skip": 0 });
    app.call(kind.command(), args, move |app, reply, _| {
        let log = state(app).reads.logs.get_mut(&at);
        let Some(log) = log.filter(|l| l.polled.issued == token) else {
            return;
        };
        log.loading = false;
        log.settled = true;
        match parse::<Vec<Commit>>(reply) {
            Ok(page) => {
                log.has_more = page.len() == LOG_PAGE;
                log.commits = reconcile_log(&log.commits, page);
                log.error = None;
            }
            Err(e) => log.error = Some(e),
        }
    });
}

/// The page after the ones held.
pub fn load_more(app: &mut App, id: &str, kind: LogKind) {
    let at = (id.to_string(), kind);
    let Some(log) = state(app).reads.logs.get_mut(&at).filter(|l| !l.paging) else {
        return;
    };
    log.paging = true;
    let token = log.polled.issued;
    let args = json!({ "cwd": log.polled.cwd, "limit": LOG_PAGE, "skip": log.commits.len() });
    app.call(kind.command(), args, move |app, reply, _| {
        let Some(log) = state(app).reads.logs.get_mut(&at) else {
            return;
        };
        log.paging = false;
        match parse::<Vec<Commit>>(reply) {
            // A refresh since has replaced the list this page was counted from.
            Ok(_) if log.polled.issued != token => {}
            Ok(page) => {
                log.has_more = page.len() == LOG_PAGE;
                // A commit made between the two reads shifts the window, so the
                // page can repeat a row already on screen.
                let mut all = (*log.commits).clone();
                for commit in page {
                    if all.iter().all(|c| c.sha != commit.sha) {
                        all.push(commit);
                    }
                }
                log.commits = Rc::new(all);
            }
            Err(e) => log.error = Some(e),
        }
    });
}

/// Where a read back starts, as the key its answer is kept under. `before`
/// moves only when a page lands, so a session streaming turns asks once.
pub fn older_key(id: &str, before: Option<u64>, need: usize) -> Option<String> {
    let before = before.filter(|_| need > 0)?;
    Some(format!("{id}:{before}:{need}"))
}

/// Reads back from `before` for `need` more turns that wrote. A transcript
/// opens on its tail, and the last write can sit above it. The pages are let
/// go: only the ranges are kept.
pub fn sync_older(app: &mut App, id: &str, before: Option<u64>, need: usize) {
    let reads = &mut state(app).reads;
    let (Some(key), Some(before)) = (older_key(id, before, need), before) else {
        reads.older.remove(id);
        return;
    };
    if reads.older(&key).is_some() {
        return;
    }
    let live = reads.next();
    let older = Older {
        key,
        live,
        ..Older::default()
    };
    reads.older.insert(id.into(), older);
    read_older(
        app,
        id.into(),
        live,
        before,
        Hunt {
            before,
            need,
            pages: 0,
            ranges: Vec::new(),
        },
    );
}

/// A read back under way: where it is, and what it has.
struct Hunt {
    before: u64,
    need: usize,
    pages: usize,
    ranges: Vec<Range>,
}

fn read_older(app: &mut App, id: String, live: u64, from: u64, mut hunt: Hunt) {
    let args = json!({ "sessionId": id, "before": hunt.before, "turns": OLDER_TURNS });
    app.call("get_session_page", args, move |app, reply, _| {
        let reads = &mut state(app).reads;
        let Some(older) = reads.older.get_mut(&id).filter(|o| o.live == live) else {
            return;
        };
        let page = match parse::<SessionPage>(reply) {
            Ok(page) => page,
            Err(e) => {
                log::warn!("reading back for the changes panel: {e}");
                let wait = OLDER_RETRY_MAX.min(Duration::from_secs(1 << older.tries.min(5)));
                older.tries += 1;
                let (need, of) = (hunt.need, id.clone());
                let waiting = after(app, live, wait, move |app, _| {
                    let still = state(app).reads.older.get(&of).is_some_and(|o| o.live == live);
                    if still {
                        let hunt = Hunt {
                            before: from,
                            need,
                            pages: 0,
                            ranges: Vec::new(),
                        };
                        read_older(app, of, live, from, hunt);
                    }
                });
                if let Some(older) = state(app).reads.older.get_mut(&id) {
                    older.timer = waiting;
                }
                return;
            }
        };
        let left = hunt.need - hunt.ranges.len();
        hunt.ranges.extend(writing_turns(&page.events, left, false).0);
        hunt.pages += 1;
        match page.older_before {
            Some(before) if hunt.pages < OLDER_PAGES && hunt.ranges.len() < hunt.need => {
                hunt.before = before;
                read_older(app, id, live, from, hunt);
            }
            _ => {
                let key = std::mem::take(&mut older.key);
                reads.older.remove(&id);
                if reads.older_found.len() >= OLDER_ANSWERS {
                    reads.older_found.remove(0);
                }
                reads.older_found.push((key, Rc::new(hunt.ranges)));
            }
        }
    });
}
