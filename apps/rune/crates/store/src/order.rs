//! The order and shape the sidebar draws sessions in (`Sidebar.tsx`'s
//! `sessionRows`, `sessionGroups`, and the rules under them). The ⌘⇧↑/↓ walk
//! reads the same list, so what it steps to is always the next row on screen.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use dray_core::projects::Project;
use dray_core::store::{SessionIndexItem, SessionStatus};

use crate::project::lead_path;
use crate::split::Split;
use crate::time::millis;

const ASIDE_AFTER_MS: i64 = 3 * 24 * 60 * 60 * 1000;
/// Rows the live list needs before it is split into stages at all.
const STATE_SPLIT_MIN: usize = 3;

/// One drawn row.
#[derive(Clone, Debug)]
pub struct Row<'a> {
    pub item: &'a SessionIndexItem,
    /// Levels below the top; a root is 0 and draws no connector.
    pub depth: usize,
    /// One flag per level above: whether that level's rail carries on below this
    /// row. The last is its own parent's, false where the line ends at the elbow.
    pub guides: Vec<bool>,
    /// Opens a rail of its own for the rows under it.
    pub opens: bool,
}

/// What a run of rows is waiting on. Declared strongest first, which is a
/// nest's ranking and the order the runs are drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    Asking,
    Completed,
    Idle,
    UnreadPr,
    Pr,
    Checks,
    Merged,
    Aside,
}

/// Stages whose single-row runs share one break.
const SHARED_BREAKS: [&[Stage]; 2] = [
    &[Stage::Asking, Stage::Completed],
    &[Stage::UnreadPr, Stage::Pr, Stage::Checks, Stage::Merged],
];

#[derive(Clone, Debug)]
pub enum Group<'a> {
    Pinned(Vec<Row<'a>>),
    Stage(Stage, Vec<Row<'a>>),
    Project(&'a str, Vec<Row<'a>>),
}

impl<'a> Group<'a> {
    pub fn rows(&self) -> &[Row<'a>] {
        match self {
            Group::Pinned(rows) | Group::Stage(_, rows) | Group::Project(_, rows) => rows,
        }
    }
}

/// A session's pull request, as far as the order cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Open { checks_running: bool },
    Merged,
}

/// What the app has heard this run. The settled list has none of it.
pub struct Live<'a> {
    pub status: &'a dyn Fn(&SessionIndexItem) -> SessionStatus,
    pub asking: &'a dyn Fn(&str) -> bool,
    pub mark: &'a dyn Fn(&SessionIndexItem) -> Option<Mark>,
    pub now: i64,
}

impl Live<'_> {
    fn stage(&self, item: &SessionIndexItem) -> Stage {
        if (self.asking)(&item.session_id) {
            return Stage::Asking;
        }
        let checks = match (self.mark)(item) {
            Some(Mark::Merged) => return Stage::Merged,
            Some(Mark::Open { checks_running }) => Some(checks_running),
            None => None,
        };
        match ((self.status)(item) == SessionStatus::Completed, checks) {
            (true, Some(_)) => Stage::UnreadPr,
            (true, None) => Stage::Completed,
            (false, None) => Stage::Idle,
            (false, Some(true)) => Stage::Checks,
            (false, Some(false)) => Stage::Pr,
        }
    }

    fn stale(&self, item: &SessionIndexItem) -> bool {
        let at = millis(&item.modified);
        // A stamp nobody can read says nothing of its age.
        at > 0 && self.now - at > ASIDE_AFTER_MS
    }
}

/// `items` newest first, each spawned session under the one that spawned it.
///
/// A child whose parent is not in `items` is a root, since a row that vanished
/// with its parent would be unreachable.
pub fn rows<'a>(items: &[&'a SessionIndexItem]) -> Vec<Row<'a>> {
    let mut newest = items.to_vec();
    newest.sort_by_key(|i| Reverse(millis(&i.modified)));
    let present: HashSet<&str> = items.iter().map(|i| i.session_id.as_str()).collect();
    let parent = |i: &SessionIndexItem| i.parent_session_id.as_deref().is_some_and(|p| present.contains(p));

    let mut children: HashMap<&str, Vec<&'a SessionIndexItem>> = HashMap::new();
    for item in newest.iter().filter(|i| parent(i)) {
        children
            .entry(item.parent_session_id.as_deref().unwrap_or_default())
            .or_default()
            .push(item);
    }

    let mut walk = Walk {
        children,
        seen: HashSet::new(),
        out: Vec::with_capacity(items.len()),
    };
    for root in newest.iter().filter(|i| !parent(i)) {
        walk.visit(root, Vec::new());
    }
    // A cycle in the index reaches no root. A strange order beats a lost row.
    for stranded in &newest {
        walk.visit(stranded, Vec::new());
    }
    walk.out
}

struct Walk<'a> {
    children: HashMap<&'a str, Vec<&'a SessionIndexItem>>,
    seen: HashSet<&'a str>,
    out: Vec<Row<'a>>,
}

impl<'a> Walk<'a> {
    fn visit(&mut self, item: &'a SessionIndexItem, guides: Vec<bool>) {
        if !self.seen.insert(&item.session_id) {
            return;
        }
        let at = self.out.len();
        self.out.push(Row {
            item,
            depth: guides.len(),
            guides: guides.clone(),
            opens: false,
        });
        // Unseen ones alone: the last *drawn* child is what closes the rail.
        let kids: Vec<_> = self
            .children
            .get(item.session_id.as_str())
            .into_iter()
            .flatten()
            .copied()
            .filter(|c| !self.seen.contains(c.session_id.as_str()))
            .collect();
        for (i, kid) in kids.iter().enumerate() {
            let mut below = guides.clone();
            below.push(i + 1 < kids.len());
            self.visit(kid, below);
        }
        self.out[at].opens = self.out.len() > at + 1;
    }
}

/// The active list: the reader's pins, then one run per [`Stage`] across every
/// project. A nest goes where the strongest thing in it belongs.
pub fn live_groups<'a>(items: &[&'a SessionIndexItem], live: &Live) -> Vec<Group<'a>> {
    let (pinned, rest) = split_pinned(items);
    let (aside, active) = split_aside(&rest, live);

    let stage = |nest: &[Row]| nest.iter().map(|r| live.stage(r.item)).min().unwrap_or(Stage::Idle);
    let mut runs = stage_runs(nests(rows(&active)), stage, &SHARED_BREAKS);
    let aside = rows(&aside);
    if !aside.is_empty() {
        runs.push((Stage::Aside, aside));
    }

    let pinned = rows(&pinned);
    let lead = (!pinned.is_empty()).then_some(Group::Pinned(pinned));
    lead.into_iter()
        .chain(runs.into_iter().map(|(stage, rows)| Group::Stage(stage, rows)))
        .collect()
}

/// The settled list: one run per project, in the project list's own order, with
/// a project no longer attached after the rest.
pub fn settled_groups<'a>(items: &[&'a SessionIndexItem], projects: &'a [Project]) -> Vec<Group<'a>> {
    let mut runs: Vec<(&'a str, Vec<Row<'a>>)> = Vec::new();
    for nest in nests(rows(items)) {
        // The root's: a spawned session stays under its parent whatever repo it ran in.
        let path = lead_path(projects, &nest[0].item.project_path);
        match runs.iter_mut().find(|(p, _)| *p == path) {
            Some((_, run)) => run.extend(nest),
            None => runs.push((path, nest)),
        }
    }
    runs.sort_by_key(|(path, _)| projects.iter().position(|p| p.path == *path).unwrap_or(usize::MAX));
    runs.into_iter()
        .map(|(path, rows)| Group::Project(path, rows))
        .collect()
}

/// Files whole nests into one run per stage, strongest first. The bot's Tasks
/// tab splits its own rows by its own stages with this.
pub fn stage_runs<S: Copy + Ord, R>(
    nests: Vec<Vec<R>>,
    stage: impl Fn(&[R]) -> S,
    shared: &[&[S]],
) -> Vec<(S, Vec<R>)> {
    let mut runs: Vec<(S, Vec<R>)> = Vec::new();
    // A short list is one run: there is nothing to scan in two rows.
    let nests = if nests.iter().map(Vec::len).sum::<usize>() < STATE_SPLIT_MIN {
        let flat: Vec<R> = nests.into_iter().flatten().collect();
        if flat.is_empty() { Vec::new() } else { vec![flat] }
    } else {
        nests
    };
    for nest in nests {
        let stage = stage(&nest);
        match runs.iter_mut().find(|(s, _)| *s == stage) {
            Some((_, run)) => run.extend(nest),
            None => runs.push((stage, nest)),
        }
    }
    runs.sort_by_key(|(stage, _)| *stage);
    share_breaks(&mut runs, shared);
    runs
}

/// The split groups as runs of their own, in grid order, and the sessions left
/// for the rest of the list. A member is drawn in its group and nowhere else,
/// a pinned one too, with no rails: its children stay in the list.
pub fn split_runs<'a, 's>(
    items: &[&'a SessionIndexItem],
    splits: &'s [Split],
) -> (Vec<(&'s Split, Vec<Row<'a>>)>, Vec<&'a SessionIndexItem>) {
    let row = |id: &str| {
        let item = items.iter().find(|i| i.session_id == id)?;
        Some(Row {
            item,
            depth: 0,
            guides: Vec::new(),
            opens: false,
        })
    };
    let runs = splits
        .iter()
        .map(|split| (split, split.members().filter_map(row).collect::<Vec<_>>()));
    let runs = runs.filter(|(_, rows)| !rows.is_empty()).collect();
    let rest = items
        .iter()
        .copied()
        .filter(|i| !splits.iter().any(|s| s.holds(&i.session_id)));
    (runs, rest.collect())
}

/// One run of the settled list, or a project's drafts.
#[derive(Clone, Debug)]
pub enum Placed<'a, D> {
    Sessions(Group<'a>),
    Drafts(&'a str, Vec<&'a D>),
}

/// The runs with each project's drafts ahead of its sessions, newest first. A
/// project with drafts alone gets a run at its place in the order, and one
/// nobody attached goes last. Apart from the ⌘⇧↑/↓ walk, which steps sessions.
/// `of` says a draft's project and when it was made.
pub fn place_drafts<'a, D>(
    groups: Vec<Group<'a>>,
    drafts: &'a [D],
    projects: &'a [Project],
    of: impl Fn(&'a D) -> (&'a str, &'a str),
) -> Vec<Placed<'a, D>> {
    let mut newest: Vec<&D> = drafts.iter().collect();
    newest.sort_by(|a, b| of(b).1.cmp(of(a).1));
    let mut waiting: Vec<(&str, Vec<&D>)> = Vec::new();
    for draft in newest {
        let path = lead_path(projects, of(draft).0);
        match waiting.iter_mut().find(|(p, _)| *p == path) {
            Some((_, run)) => run.push(draft),
            None => waiting.push((path, vec![draft])),
        }
    }
    let rank = |path: &str| projects.iter().position(|p| p.path == path).unwrap_or(usize::MAX);
    waiting.sort_by_key(|(path, _)| rank(path));
    let with_sessions: HashSet<String> = groups
        .iter()
        .filter_map(|g| match g {
            Group::Project(path, _) => Some(path.to_string()),
            _ => None,
        })
        .collect();

    let mut out = Vec::new();
    for group in groups {
        if let Group::Project(path, _) = &group {
            let ahead = |(p, _): &(&str, Vec<&D>)| p == path || (!with_sessions.contains(*p) && rank(p) < rank(path));
            let (now, later) = waiting.into_iter().partition(ahead);
            waiting = later;
            let now: Vec<(&str, Vec<&D>)> = now;
            out.extend(now.into_iter().map(|(path, run)| Placed::Drafts(path, run)));
        }
        out.push(Placed::Sessions(group));
    }
    out.extend(waiting.into_iter().map(|(path, run)| Placed::Drafts(path, run)));
    out
}

/// The rows a query leaves, by title alone, in any case. Applied ahead of
/// grouping, so a heading draws only over a row and the walk steps what is
/// drawn. No fuzzy match: a ranked list could not keep the order the rails need.
pub fn filter_sessions<'a>(items: &[&'a SessionIndexItem], query: &str) -> Vec<&'a SessionIndexItem> {
    let needle = query.trim().to_lowercase();
    let hit = |i: &&SessionIndexItem| needle.is_empty() || i.title.to_lowercase().contains(&needle);
    items.iter().copied().filter(hit).collect()
}

/// The order drawn, one run to a step: a split group, the pins, a stage, or a
/// settled project where `live` is `None`. Flat, it is the order ⌘⇧↑/↓ walks,
/// so the walk and the eye agree on which row is next.
pub fn units<'a>(
    items: &[&'a SessionIndexItem],
    live: Option<&Live>,
    projects: &'a [Project],
    splits: &[Split],
) -> Vec<Vec<&'a SessionIndexItem>> {
    let (split, rest) = split_runs(items, splits);
    let groups = live.map_or_else(|| settled_groups(&rest, projects), |live| live_groups(&rest, live));
    let of = |rows: &[Row<'a>]| rows.iter().map(|r| r.item).collect();
    let split = split.iter().map(|(_, rows)| of(rows));
    split.chain(groups.iter().map(|g| of(g.rows()))).collect()
}

/// Whether a row hangs under one in the list, so the menu never offers to cut
/// a link that is not drawn.
pub fn is_nested(item: &SessionIndexItem, drawn: &[&SessionIndexItem]) -> bool {
    let parent = item.parent_session_id.as_deref();
    parent.is_some_and(|p| drawn.iter().any(|i| i.session_id == p))
}

/// Each root with everything drawn under it.
fn nests(rows: Vec<Row>) -> Vec<Vec<Row>> {
    let mut nests: Vec<Vec<Row>> = Vec::new();
    for row in rows {
        match nests.last_mut() {
            Some(nest) if row.depth > 0 => nest.push(row),
            _ => nests.push(vec![row]),
        }
    }
    nests
}

/// Folds neighbouring one-row runs of a family together: a lone row between two
/// breaks reads as a heading. A stage holding nothing is no neighbour.
fn share_breaks<S: PartialEq, R>(runs: &mut Vec<(S, Vec<R>)>, shared: &[&[S]]) {
    for family in shared {
        let mut into: Option<usize> = None;
        let mut at = 0;
        while at < runs.len() {
            if !family.contains(&runs[at].0) {
                at += 1;
                continue;
            }
            match into {
                _ if runs[at].1.len() > 1 => into = None,
                Some(host) => {
                    let (_, rows) = runs.remove(at);
                    runs[host].1.extend(rows);
                    continue;
                }
                None => into = Some(at),
            }
            at += 1;
        }
    }
}

type Halves<'a> = (Vec<&'a SessionIndexItem>, Vec<&'a SessionIndexItem>);

/// Sessions pinned, or under one that is, and the rest. Set aside outranks a
/// pin only inherited.
fn split_pinned<'a>(items: &[&'a SessionIndexItem]) -> Halves<'a> {
    let by_id: HashMap<&str, &SessionIndexItem> = items.iter().map(|i| (i.session_id.as_str(), *i)).collect();
    items.iter().partition(|item| {
        let mut seen = HashSet::new();
        let mut at = (!item.aside).then_some(**item);
        while let Some(i) = at.filter(|i| seen.insert(i.session_id.as_str())) {
            if i.pinned {
                return true;
            }
            at = i.parent_session_id.as_deref().and_then(|p| by_id.get(p).copied());
        }
        false
    })
}

/// Sessions out of the way — set aside by hand, or three days untouched — and
/// the rest. A stale one stays while anything under it still moves.
fn split_aside<'a>(items: &[&'a SessionIndexItem], live: &Live) -> Halves<'a> {
    let mut kids: HashMap<&str, Vec<&SessionIndexItem>> = HashMap::new();
    for item in items {
        if let Some(parent) = &item.parent_session_id {
            kids.entry(parent).or_default().push(item);
        }
    }
    fn moving<'a>(
        item: &'a SessionIndexItem,
        kids: &HashMap<&str, Vec<&'a SessionIndexItem>>,
        live: &Live,
        memo: &mut HashMap<&'a str, bool>,
    ) -> bool {
        if let Some(&known) = memo.get(item.session_id.as_str()) {
            return known;
        }
        // Answered false before the children are asked, or a cycle recurses for ever.
        memo.insert(&item.session_id, false);
        let below = kids.get(item.session_id.as_str());
        let moves = (!item.aside && !live.stale(item))
            || below.is_some_and(|kids_of| kids_of.iter().any(|k| moving(k, kids, live, memo)));
        memo.insert(&item.session_id, moves);
        moves
    }
    let mut memo = HashMap::new();
    items
        .iter()
        .partition(|item| item.aside || !moving(item, &kids, live, &mut memo))
}

#[cfg(test)]
mod tests;
