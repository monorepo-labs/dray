//! Pictures in chats: which hold their real pixels, within one budget, and what
//! each drew from, remembered across mounts (`lib/imageCache.ts`).
//!
//! No drawing and no reading here, so every rule is testable alone. Each mounted
//! picture is in one of three tiers:
//!
//! - **drawn**: decoded. On screen always; beyond that the nearest first,
//!   within [`BUDGET_BYTES`].
//! - **warm**: near the view but not drawn. A file read through `read_file`
//!   keeps its bytes, so drawing it is a decode and not a read.
//! - **far**: a placeholder of its [`crate::Size`], holding nothing.
//!
//! Where each mounted copy sits is its [`View`]. One plan over every picture,
//! run after any change, picks the drawn set in this order of what goes first:
//!
//! 1. on screen in a chat left earlier, or a pane hidden earlier;
//! 2. near the view, farthest first;
//! 3. on screen in the chat left last, so a switch back beats drawing ahead;
//! 4. never what is on screen, even over budget.
//!
//! A picture on screen when its chat is left keeps its pixels, so a switch back
//! paints in its first frame, and goes [`KEPT_FOR_MS`] later unless the reader
//! came back.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use ui_base::{Value, json};

use crate::Size;
use crate::clip::is_far;

/// Where one mounted copy of a picture sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Visible,
    /// Within [`crate::NEAR_SCREENS`] of the view, so warm, and drawn if it fits.
    Near,
    Far,
    /// Its pane is hidden and still mounted. Frozen as it was, kept like a left
    /// chat's, so showing the pane draws no placeholders.
    Hidden,
    /// Off screen, but the viewer is on it or a step away ([`viewed_around`]).
    Viewing,
    /// Mounted, not yet seen by the observer. A switch mounts, unmounts and
    /// mounts again within a frame, so this counts as on screen in the chat just
    /// left, or that first pass frees what was kept for the second.
    Unreported,
}

/// Decoded bytes of every drawn picture, at 4 a pixel and each picture once,
/// plus every held file read through `read_file`: about six 2880×1800
/// screenshots, which is the screen and one more each way.
pub const BUDGET_BYTES: usize = 128 * 1024 * 1024;

/// How long a picture outlives the chat it was left on screen in.
pub const KEPT_FOR_MS: i64 = 2 * 60 * 1000;

/// Leaves this close together are one chat's: its rows unmount in one frame.
const SAME_LEAVE_MS: i64 = 1000;

/// What a picture never measured is taken to cost: a Retina screenshot.
const UNKNOWN_COST: usize = 2880 * 1800 * 4;

/// Paths remembered as refused. Strings alone, so a cap on count is enough.
const REFUSED_CAP: usize = 1000;

/// The key refusals are kept under, the React app's. Kept beside the sizes: a
/// known size skips the probe that would learn a refusal, which is too late to
/// read ahead of the screen.
pub(crate) const REFUSED_KEY: &str = "dray.pictureRefused";

/// What a picture draws from. Equal where the bytes behind it are the same ones.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// A file in one of Dray's own folders, written once and read again freely.
    File,
    /// A file read through `read_file`, whose bytes are held under this number.
    Read(u64),
}

struct Entry {
    source: Source,
    /// Fingerprint and length of the bytes behind a [`Source::Read`].
    print: Option<(u64, usize)>,
    /// Kept for a switch back while nothing mounts it.
    pinned: bool,
}

impl Entry {
    fn bytes(&self) -> usize {
        self.print.map_or(0, |(_, len)| len)
    }
}

struct Hold {
    view: View,
    distance: f32,
    since: i64,
    /// A row moving within a frame mounts its new copy before the old one goes.
    mounts: u32,
}

/// What `key` drew from last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cached {
    pub source: Source,
    /// Read through `read_file`, so the file may have been rewritten since:
    /// agents retake `/tmp/shot.png` under one name. Dray's own files are
    /// written once.
    pub recheck: bool,
    /// Kept for a switch back, so it paints in its first frame.
    pub decoded: bool,
}

pub struct Cache {
    budget: usize,
    entries: HashMap<String, Entry>,
    /// By picture, then by the copy's own name on screen.
    holds: HashMap<String, HashMap<String, Hold>>,
    /// Unmounted pictures kept for a switch back, by when their chat was left.
    kept: HashMap<String, i64>,
    drawn: HashSet<String>,
    warm: HashSet<String>,
    /// Bytes replaced while their picture was mounted, let go once it is not.
    retired: HashMap<String, Vec<u64>>,
    /// Every held file's bytes, by the number in its [`Source::Read`].
    bytes: HashMap<u64, Arc<[u8]>>,
    next_id: u64,
    refused: VecDeque<String>,
    revisions: HashMap<String, u64>,
}

impl Default for Cache {
    fn default() -> Cache {
        Cache::with_budget(BUDGET_BYTES)
    }
}

impl Cache {
    /// Empty, with a budget a test can fill.
    pub fn with_budget(budget: usize) -> Cache {
        Cache {
            budget,
            entries: HashMap::new(),
            holds: HashMap::new(),
            kept: HashMap::new(),
            drawn: HashSet::new(),
            warm: HashSet::new(),
            retired: HashMap::new(),
            bytes: HashMap::new(),
            next_id: 0,
            refused: VecDeque::new(),
            revisions: HashMap::new(),
        }
    }

    pub fn cached(&self, key: &str) -> Option<Cached> {
        self.entries.get(key).map(|e| Cached {
            source: e.source.clone(),
            recheck: e.print.is_some(),
            decoded: e.pinned,
        })
    }

    /// The bytes behind a [`Source::Read`], while they are held.
    pub fn bytes(&self, source: &Source) -> Option<Arc<[u8]>> {
        match source {
            Source::File => None,
            Source::Read(id) => self.bytes.get(id).cloned(),
        }
    }

    /// True while `source` is still what this cache answers for `key`.
    pub fn is_live(&self, key: &str, source: &Source) -> bool {
        self.entries.get(key).is_some_and(|e| e.source == *source)
            || matches!(source, Source::Read(id) if self.retired.get(key).is_some_and(|r| r.contains(id)))
    }

    /// True while `key` should draw its real picture rather than a placeholder.
    pub fn is_drawn(&self, key: &str) -> bool {
        self.drawn.contains(key)
    }

    /// True while `key` should hold its bytes, drawn or not: a file read through
    /// `read_file` reads ahead of being drawn.
    pub fn wants_bytes(&self, key: &str) -> bool {
        self.drawn.contains(key) || self.warm.contains(key)
    }

    #[cfg(test)]
    /// Moves whenever `key` changes tier or what it draws from.
    pub fn revision(&self, key: &str) -> u64 {
        self.revisions.get(key).copied().unwrap_or(0)
    }

    /// Whether anything on screen shows `key`.
    pub fn is_mounted(&self, key: &str) -> bool {
        self.holds.contains_key(key)
    }

    /// How far off screen `key`'s nearest copy is, 0 on screen.
    pub fn distance(&self, key: &str) -> f32 {
        let copies = self.holds.get(key).into_iter().flat_map(HashMap::values);
        copies
            .map(|h| if h.view == View::Visible { 0.0 } else { h.distance })
            .fold(f32::INFINITY, f32::min)
    }

    /// Copy `id` of `key` mounted.
    pub fn hold(&mut self, key: &str, id: &str, now: i64) {
        self.kept.remove(key);
        let copies = self.holds.entry(key.into()).or_default();
        let hold = copies.entry(id.into()).or_insert(Hold {
            view: View::Unreported,
            distance: 0.0,
            since: now,
            mounts: 0,
        });
        hold.mounts += 1;
    }

    /// Where copy `id` sits now, and how many pixels off screen.
    pub fn see(&mut self, key: &str, id: &str, view: View, distance: f32, now: i64) {
        let Some(hold) = self.holds.get_mut(key).and_then(|h| h.get_mut(id)) else {
            return;
        };
        if view == View::Hidden && hold.view != View::Hidden {
            hold.since = now;
        }
        hold.view = view;
        hold.distance = distance;
    }

    /// Copy `id` unmounted. On screen as it went, the picture is kept. `reading`
    /// says a read of it is on its way, which then lands into the kept picture.
    pub fn release(&mut self, key: &str, id: &str, reading: bool, now: i64) {
        let Some(copies) = self.holds.get_mut(key) else { return };
        let Some(hold) = copies.get_mut(id) else { return };
        hold.mounts -= 1;
        if hold.mounts > 0 {
            return;
        }
        let (view, since) = (hold.view, hold.since);
        copies.remove(id);
        if copies.is_empty() {
            self.holds.remove(key);
        }
        let in_view = matches!(view, View::Visible | View::Unreported | View::Hidden);
        if in_view && self.drawn.contains(key) && (self.entries.contains_key(key) || reading) {
            let at = if view == View::Hidden { since } else { now };
            let kept = self.kept.entry(key.into()).or_insert(at);
            *kept = at.max(*kept);
        }
        if self.holds.contains_key(key) {
            return;
        }
        for id in self.retired.remove(key).unwrap_or_default() {
            self.bytes.remove(&id);
        }
        if !self.kept.contains_key(key) {
            self.forget(key);
        } else if let Some(entry) = self.entries.get_mut(key) {
            entry.pinned = true;
        }
    }

    /// Records that Dray's own file `key` drew by itself.
    pub fn remember(&mut self, key: &str) {
        if self.entries.get(key).is_none_or(|e| e.source != Source::File) {
            self.put(key, Source::File, None);
        }
    }

    /// `bytes` came back from reading `key`. Answers what to draw: the source it
    /// had where the bytes are the same, so a recheck of an unchanged file swaps
    /// nothing. [`Cache::is_live`] is false of an answer nothing wants any more.
    pub fn read(&mut self, key: &str, bytes: Arc<[u8]>) -> Source {
        let print = (fingerprint(&bytes), bytes.len());
        if let Some(old) = self.entries.get(key).filter(|e| e.print == Some(print)) {
            return old.source.clone();
        }
        self.next_id += 1;
        let source = Source::Read(self.next_id);
        self.bytes.insert(self.next_id, bytes);
        self.put(key, source.clone(), Some(print));
        source
    }

    /// Forgets `key`, for a file that stopped loading: moved or deleted.
    pub fn forget(&mut self, key: &str) {
        if let Some(entry) = self.entries.remove(key) {
            self.let_bytes_go(&entry);
        }
    }

    /// True while `key` should start reading through `read_file`: it wants its
    /// bytes, nothing is cached, and it is no file of Dray's own.
    pub fn needs_read(&self, key: &str) -> bool {
        self.wants_bytes(key) && !self.entries.contains_key(key) && self.was_refused(key)
    }

    /// True once `path` has turned out to be outside Dray's own folders.
    pub fn was_refused(&self, path: &str) -> bool {
        self.refused.iter().any(|p| p == path)
    }

    /// So its next mount goes straight to `read_file`, and one of this machine's
    /// does in a later launch too.
    pub fn mark_refused(&mut self, path: &str) {
        self.refused.retain(|p| p != path);
        self.refused.push_back(path.into());
        if self.refused.len() > REFUSED_CAP {
            self.refused.pop_front();
        }
    }

    pub fn load_refused(&mut self, saved: Option<&Value>) {
        let paths = saved.and_then(Value::as_array).into_iter().flatten();
        let paths = paths.filter_map(Value::as_str).filter(|p| !is_far(p));
        self.refused = paths.map(String::from).collect();
    }

    /// This machine's alone: another's may only have been away, which reads the
    /// same as a refusal here.
    pub fn save_refused(&self) -> Value {
        json!(self.refused.iter().filter(|p| !is_far(p)).collect::<Vec<_>>())
    }

    /// What every drawn picture comes to, decoded.
    pub fn drawn_bytes(&self, size: impl Fn(&str) -> Option<Size>) -> usize {
        self.drawn.iter().map(|key| cost(size(key))).sum()
    }

    #[cfg(test)]
    /// What the budget counts now: drawn pictures' pixels, kept ones' and every
    /// held file.
    pub fn held_bytes(&self, size: impl Fn(&str) -> Option<Size>) -> usize {
        let drawn = self.drawn_bytes(&size);
        let held = self.entries.iter().map(|(key, e)| {
            let pinned = e.pinned && !self.drawn.contains(key);
            e.bytes() + if pinned { cost(size(key)) } else { 0 }
        });
        drawn + held.sum::<usize>()
    }

    /// When the next kept picture is due to go, if any is kept.
    pub fn next_expiry(&self) -> Option<i64> {
        self.kept.values().min().map(|at| at + KEPT_FOR_MS)
    }

    /// Picks what is drawn and what is warm, and lets the rest go. Answers the
    /// pictures that changed.
    pub fn plan(&mut self, now: i64, size: impl Fn(&str) -> Option<Size>) -> Vec<String> {
        let late: Vec<String> = self
            .kept
            .extract_if(|_, at| *at + KEPT_FOR_MS <= now)
            .map(|(k, _)| k)
            .collect();
        for key in late {
            if !self.holds.contains_key(&key) {
                self.forget(&key);
            }
        }

        let warm = self.warm_now();
        let reserved: usize = warm.iter().filter_map(|key| Some(self.entries.get(key)?.bytes())).sum();
        let next = rank_drawn(self.candidates(&warm, &size), self.budget.saturating_sub(reserved));
        let mut changed: Vec<String> = self.drawn.symmetric_difference(&next).cloned().collect();
        changed.extend(self.warm.symmetric_difference(&warm).cloned());
        changed.sort();
        changed.dedup();
        self.drawn = next;
        self.warm = warm;
        for key in &changed {
            if !self.wants_bytes(key) {
                self.let_go(key);
            }
        }
        // A picture mounted again and drawn by the page is no longer only kept.
        for (key, copies) in &self.holds {
            if copies.values().any(|h| h.view != View::Unreported)
                && let Some(entry) = self.entries.get_mut(key)
            {
                entry.pinned = false;
            }
        }
        for key in &changed {
            self.touch(key);
        }
        changed
    }

    fn warm_now(&self) -> HashSet<String> {
        let near = |h: &Hold| matches!(h.view, View::Near | View::Viewing);
        let copies = self.holds.iter().filter(|(_, copies)| copies.values().any(near));
        copies.map(|(key, _)| key.clone()).collect()
    }

    /// Warm pictures' bytes are held whether drawn or not, so they come off the
    /// budget first and near pictures are ranked on their pixels alone.
    fn candidates(&self, warm: &HashSet<String>, size: impl Fn(&str) -> Option<Size>) -> Vec<Candidate> {
        let hidden = self.holds.values().flat_map(HashMap::values);
        let hidden = hidden.filter(|h| h.view == View::Hidden).map(|h| h.since);
        let newest = self.kept.values().copied().chain(hidden).max().unwrap_or(i64::MIN);
        let left = |at: i64| {
            let last = at >= newest.saturating_sub(SAME_LEAVE_MS);
            (if last { LEFT_LAST } else { LEFT_EARLIER }, -at as f64)
        };

        let mut out: HashMap<&str, (u8, f64)> = HashMap::new();
        let mut consider = |key, (tier, order): (u8, f64)| {
            let best = out.entry(key).or_insert((tier, order));
            if tier > best.0 || (tier == best.0 && order < best.1) {
                *best = (tier, order);
            }
        };
        for (key, copies) in &self.holds {
            for hold in copies.values() {
                match hold.view {
                    View::Visible => consider(key, (ON_SCREEN, 0.0)),
                    // Keeps what a remount found drawn; draws nothing new, or
                    // opening a chat would start drawing its whole window before
                    // anything reported.
                    View::Unreported if self.drawn.contains(key) => consider(key, (LEFT_LAST, 0.0)),
                    View::Viewing => consider(key, (NEAR, -1.0)),
                    View::Near => consider(key, (NEAR, f64::from(hold.distance))),
                    View::Hidden => consider(key, left(hold.since)),
                    View::Unreported | View::Far => {}
                }
            }
        }
        for (key, at) in &self.kept {
            consider(key, left(*at));
        }
        let candidates = out.into_iter().map(|(key, (tier, order))| {
            let held = self.entries.get(key).filter(|_| !warm.contains(key));
            Candidate {
                key: key.into(),
                tier,
                order,
                cost: cost(size(key)) + held.map_or(0, Entry::bytes),
            }
        });
        candidates.collect()
    }

    /// Frees what `key` held now that it is neither drawn nor warm. A mounted
    /// picture remembers it is Dray's own file, which costs nothing undrawn, but
    /// not a read one's bytes, which are read again when it comes near.
    fn let_go(&mut self, key: &str) {
        if !self.holds.contains_key(key) {
            self.kept.remove(key);
            return self.forget(key);
        }
        if self.entries.get(key).is_some_and(|e| e.print.is_some()) {
            self.forget(key);
        } else if let Some(entry) = self.entries.get_mut(key) {
            entry.pinned = false;
        }
    }

    fn put(&mut self, key: &str, source: Source, print: Option<(u64, usize)>) {
        let mounted = self.holds.contains_key(key);
        if let Some(old) = self.entries.remove(key) {
            match old.source {
                // Still drawn until what replaces it has decoded.
                Source::Read(id) if mounted => self.retired.entry(key.into()).or_default().push(id),
                _ => self.let_bytes_go(&old),
            }
        }
        let entry = Entry {
            source,
            print,
            pinned: !mounted,
        };
        // A read landing after its picture unmounted out of view, or went far,
        // has nothing to draw: it reads again when it comes near.
        let stale = if mounted {
            print.is_some() && !self.wants_bytes(key)
        } else {
            !self.kept.contains_key(key)
        };
        if stale {
            return self.let_bytes_go(&entry);
        }
        self.entries.insert(key.into(), entry);
        self.touch(key);
    }

    fn let_bytes_go(&mut self, entry: &Entry) {
        if let Source::Read(id) = entry.source {
            self.bytes.remove(&id);
        }
    }

    fn touch(&mut self, key: &str) {
        *self.revisions.entry(key.into()).or_default() += 1;
    }
}

/// Which of a viewer's `count` items stay warm while it is open on `at`: that
/// one and a step either way, wrapping as its arrows do. The rest read when
/// stepped to, so a message of sixty screenshots holds three files, not sixty.
pub fn viewed_around(count: usize, at: usize) -> HashSet<usize> {
    if count == 0 {
        return HashSet::new();
    }
    let at = at.min(count - 1);
    [at + count - 1, at, at + 1].map(|i| i % count).into()
}

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    key: String,
    tier: u8,
    order: f64,
    cost: usize,
}

const ON_SCREEN: u8 = 4;
const LEFT_LAST: u8 = 3;
const NEAR: u8 = 2;
const LEFT_EARLIER: u8 = 1;

/// Which pictures are drawn: by tier, highest first, then by order, lowest
/// first, while their cost fits in `cap`. On screen, always.
fn rank_drawn(mut candidates: Vec<Candidate>, cap: usize) -> HashSet<String> {
    candidates.sort_by(|a, b| {
        let tier = b.tier.cmp(&a.tier);
        tier.then(a.order.total_cmp(&b.order)).then_with(|| a.key.cmp(&b.key))
    });
    let mut used = 0;
    let mut out = HashSet::new();
    for c in candidates {
        if c.tier < ON_SCREEN && used + c.cost > cap {
            continue;
        }
        used += c.cost;
        out.insert(c.key);
    }
    out
}

fn cost(size: Option<Size>) -> usize {
    size.map_or(UNKNOWN_COST, Size::pixels)
}

/// FNV-1a: telling a rewritten file from the same one, not resisting anyone.
pub(crate) fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, b| {
        (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
#[path = "tests/cache.rs"]
mod tests;
