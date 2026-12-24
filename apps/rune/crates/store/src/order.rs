//! The order and shape the sidebar draws sessions in (`Sidebar.tsx`'s
//! `sessionRows`, `sessionGroups`, and the rules under them). The ⌘⇧↑/↓ walk
//! reads the same list, so what it steps to is always the next row on screen.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use dray_core::projects::Project;
use dray_core::store::{SessionIndexItem, SessionStatus};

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
    let mut runs: Vec<(Stage, Vec<Row<'a>>)> = Vec::new();
    let mut file = |stage: Stage, rows: Vec<Row<'a>>| match runs.iter_mut().find(|(s, _)| *s == stage) {
        Some((_, run)) => run.extend(rows),
        None => runs.push((stage, rows)),
    };
    let nests = nests(rows(&active));
    if nests.iter().map(Vec::len).sum::<usize>() < STATE_SPLIT_MIN {
        let flat: Vec<_> = nests.into_iter().flatten().collect();
        if !flat.is_empty() {
            file(stage(&flat), flat);
        }
    } else {
        for nest in nests {
            file(stage(&nest), nest);
        }
    }
    runs.sort_by_key(|(stage, _)| *stage);
    share_breaks(&mut runs);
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
pub fn settled_groups<'a>(items: &[&'a SessionIndexItem], projects: &[Project]) -> Vec<Group<'a>> {
    let mut runs: Vec<(&'a str, Vec<Row<'a>>)> = Vec::new();
    for nest in nests(rows(items)) {
        // The root's: a spawned session stays under its parent whatever repo it ran in.
        let path = nest[0].item.project_path.as_str();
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
fn share_breaks(runs: &mut Vec<(Stage, Vec<Row>)>) {
    for family in SHARED_BREAKS {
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

type Split<'a> = (Vec<&'a SessionIndexItem>, Vec<&'a SessionIndexItem>);

/// Sessions pinned, or under one that is, and the rest. Set aside outranks a
/// pin only inherited.
fn split_pinned<'a>(items: &[&'a SessionIndexItem]) -> Split<'a> {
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
fn split_aside<'a>(items: &[&'a SessionIndexItem], live: &Live) -> Split<'a> {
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
