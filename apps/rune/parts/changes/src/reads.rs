//! Every read behind the two screens, and what they remember of the answers
//! (`hooks/useChanges.ts`, `useRepo.ts`).
//!
//! React runs these from effects. Here a screen draws an element whose key is
//! the effect's dependencies (`fx` in lib.rs), and its mount calls `sync`.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use ui_base::store::{place::server_of, unreached};
use ui_base::{App, Reply, error_text, json};
use ui_code::{Opened, Sides};

use crate::commit::reconcile_log;
use crate::data::{ChangeSet, ChangedFile, Commit, FileVersions, Unreadable};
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
    timer: u64,
    /// Its server was out of reach: it is read again once that is back.
    missed: bool,
}

impl RangeRead {
    /// Whether a read is due once the debounce has passed.
    #[cfg(test)]
    pub fn waits(&self) -> bool {
        self.timer != 0
    }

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
    timer: u64,
    /// Its server was out of reach: it is read again once that is back.
    missed: bool,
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

/// A file's two sides, or why there is nothing to draw.
pub struct Loaded {
    pub sides: Sides,
    pub unreadable: Option<Unreadable>,
}

/// One file on screen, and what the reader did to its diff.
#[derive(Default)]
pub struct FileRead {
    key: String,
    pub loaded: Option<Rc<Loaded>>,
    pub error: Option<String>,
    /// The folds and long lines the reader opened.
    pub opened: Opened,
    /// Where the reader left it, for a pane that comes back.
    pub scroll: Rc<Cell<f32>>,
    /// The read that is out, or 0.
    issued: u64,
}

impl FileRead {
    /// What everything drawn of the diff follows from.
    pub fn version(&self) -> (&str, u64) {
        (&self.key, self.opened.version())
    }
}

/// Where a file's diff is drawn: the session, and the panel row's path or
/// `None` for the Diff view's pane.
pub type Spot = (String, Option<String>);

#[derive(Default)]
pub struct Reads {
    /// Least recently written first, as are the other caches here.
    change_sets: Vec<(String, Rc<ChangeSet>)>,
    files_read: Vec<(String, Rc<Loaded>)>,
    file_bytes: usize,
    pub ranges: HashMap<(String, Slot), RangeRead>,
    pub logs: HashMap<(String, LogKind), LogRead>,
    pub heads: HashMap<String, HeadRead>,
    pub files: HashMap<Spot, FileRead>,
    /// Numbers requests and timers, so a late one is known for what it is.
    last: u64,
}

impl Reads {
    pub fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// Whether a commit list or HEAD of `id` is owed a read.
    #[cfg(test)]
    pub fn missed(&self, id: &str) -> bool {
        let logs = self.logs.iter().filter(|((of, _), _)| of == id);
        let mut polled = logs.map(|(_, l)| &l.polled);
        polled.any(|p| p.missed) || self.heads.get(id).is_some_and(|h| h.polled.missed)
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

    fn remember_file(&mut self, key: String, file: Rc<Loaded>) {
        self.file_bytes += size_of(&file);
        if let Some(at) = self.files_read.iter().position(|(k, _)| *k == key) {
            self.file_bytes -= size_of(&self.files_read.remove(at).1);
        }
        self.files_read.push((key, file));
        // One entry over the budget by itself is kept: it is what is being read.
        while self.file_bytes > FILE_BYTES_BUDGET && self.files_read.len() > 1 {
            self.file_bytes -= size_of(&self.files_read.remove(0).1);
        }
    }

    /// The session's screen is gone from view: nothing of it reads until it is
    /// back, and then everything live does.
    pub fn hide(&mut self, id: &str, slots: &[Slot]) {
        for slot in slots {
            if let Some(r) = self.ranges.get_mut(&(id.into(), *slot)) {
                r.read_for = None;
                r.timer = 0;
            }
        }
        if slots.contains(&Slot::Working) {
            for kind in [LogKind::Branch, LogKind::History] {
                if let Some(log) = self.logs.get_mut(&(id.into(), kind)) {
                    log.polled.timer = 0;
                }
            }
            if let Some(head) = self.heads.get_mut(id) {
                head.polled.timer = 0;
            }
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
    }
}

fn find<T>(list: &[(String, Rc<T>)], key: &str) -> Option<Rc<T>> {
    list.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn size_of(file: &Loaded) -> usize {
    file.sides.old.as_ref().map_or(0, String::len) + file.sides.new.len() + 1
}

fn parse<T: DeserializeOwned>(reply: Reply) -> Result<T, String> {
    reply
        .map_err(|e| error_text(&e))
        .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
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
    r.timer = timer;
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
    let of = (id.to_string(), slot);
    app.after(wait, move |app, _| {
        let Some(r) = state(app).reads.ranges.get_mut(&of) else {
            return;
        };
        if r.timer == timer {
            r.read_for = Some(mark);
            read_range(app, &of.0, slot);
        }
    });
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
            Err(e) => {
                r.missed |= unreached(&e);
                r.error = Some(e);
            }
        }
    });
}

/// `server` is back: what it was out of reach for is read again, and nothing else
/// would. A hidden screen reads as it comes back on.
pub fn read_again(app: &mut App, server: &str) {
    let theirs = |cwd: &str| server_of(cwd) == server;
    let reads = &mut state(app).reads;
    let (mut ranges, mut heads, mut logs) = (Vec::new(), Vec::new(), Vec::new());
    for (at, r) in &mut reads.ranges {
        if r.missed && theirs(&r.want.cwd) {
            (r.missed, r.read_for) = (false, None);
            if r.timer != 0 {
                ranges.push((at.clone(), r.want.clone()));
            }
        }
    }
    let again = |polled: &mut Polled| {
        let due = polled.missed && theirs(&polled.cwd);
        polled.missed &= !due;
        (due && polled.timer != 0).then(|| polled.cwd.clone())
    };
    for (id, head) in &mut reads.heads {
        heads.extend(again(&mut head.polled).map(|cwd| (id.clone(), cwd)));
    }
    for (at, log) in &mut reads.logs {
        logs.extend(again(&mut log.polled).map(|cwd| (at.clone(), cwd)));
    }
    for ((id, slot), want) in ranges {
        sync_range(app, &id, slot, want);
    }
    for (id, cwd) in heads {
        sync_head(app, &id, &cwd);
    }
    for ((id, kind), cwd) in logs {
        sync_log(app, &id, kind, &cwd, true);
    }
}

/// Loads one file's two sides into `spot`.
pub fn sync_file(app: &mut App, spot: Spot, want: FileWant) {
    let key = want.key();
    let reads = &mut state(app).reads;
    let token = reads.next();
    let held = find(&reads.files_read, &key);
    let file = reads.files.entry(spot.clone()).or_default();
    if file.key != key {
        *file = FileRead {
            key: key.clone(),
            ..FileRead::default()
        };
    }
    if !want.enabled {
        file.issued = 0;
        return;
    }
    if held.is_some() || file.loaded.is_some() {
        file.loaded = held.or(file.loaded.take());
        return;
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
        let landed = parse::<FileVersions>(reply).map(|versions| {
            // A deletion has no new side and reads as emptied. An addition keeps
            // its missing old one, which is how it draws as new.
            Rc::new(Loaded {
                sides: Sides {
                    path: want.path,
                    old: versions.old_text,
                    new: versions.new_text.unwrap_or_default(),
                },
                unreadable: versions.unreadable,
            })
        });
        if let Ok(loaded) = &landed {
            reads.remember_file(key, loaded.clone());
        }
        let Some(file) = reads.files.get_mut(&spot).filter(|f| f.issued == token) else {
            return;
        };
        file.issued = 0;
        match landed {
            Ok(loaded) => {
                file.error = None;
                file.loaded = Some(loaded);
            }
            Err(e) => file.error = Some(e),
        }
    });
}

/// A closed row: what was opened in its diff goes, and what was read stays.
pub fn close_file(app: &mut App, spot: &Spot) {
    if let Some(file) = state(app).reads.files.get_mut(spot) {
        file.opened = Opened::default();
        file.issued = 0;
    }
}

/// Whether this is the first read of its directory, which waits for nothing:
/// there is nothing on screen to keep.
fn first(polled: &mut Polled, timer: u64) -> bool {
    polled.timer = timer;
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
    if first(&mut head.polled, timer) {
        return read_head(app, id);
    }
    let of = id.to_string();
    app.after(REFRESH_DEBOUNCE, move |app, _| {
        let head = state(app).reads.heads.get(&of);
        if head.is_some_and(|h| h.polled.timer == timer) {
            read_head(app, &of);
        }
    });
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
            // No repository answers null, and a failure reads the same, but for a
            // server out of reach: no answer isn't that one.
            match parse(reply) {
                Err(e) if unreached(&e) => head.polled.missed = true,
                tree => {
                    head.tree = tree.unwrap_or(None);
                    head.settled = true;
                }
            }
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
        log.polled.timer = 0;
        return;
    }
    if first(&mut log.polled, timer) {
        return read_log(app, id, kind);
    }
    let of = (id.to_string(), kind);
    app.after(REFRESH_DEBOUNCE, move |app, _| {
        let log = state(app).reads.logs.get(&of);
        if log.is_some_and(|l| l.polled.timer == timer) {
            read_log(app, &of.0, kind);
        }
    });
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
            Err(e) => {
                log.polled.missed |= unreached(&e);
                log.error = Some(e);
            }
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
