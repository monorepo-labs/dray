//! What a session started, at any depth, and what the lists show of it (`crew.ts`).

use std::collections::{HashMap, HashSet};

use dray_core::bots::Bot;
use dray_core::github::PrMark;
use dray_core::store::{SessionIndexItem, SessionStatus};

use crate::time::millis;
use crate::{Store, bots, space};

/// The live readings a row is judged by, over what the index last said.
#[derive(Clone, Copy)]
pub struct Heard<'a> {
    pub status: &'a dyn Fn(&SessionIndexItem) -> SessionStatus,
    pub asking: &'a dyn Fn(&str) -> bool,
    /// Whether its child still holds a background task.
    pub tasked: &'a dyn Fn(&str) -> bool,
    /// The ports it serves, where serving is all that is left of its work.
    pub serving: &'a dyn Fn(&str) -> Vec<u16>,
}

/// One session the selected one started, and what it is doing.
#[derive(Clone, Debug)]
pub struct CrewRow<'a> {
    pub item: &'a SessionIndexItem,
    /// A turn is running, and not standing still on a card.
    pub busy: bool,
    pub asking: bool,
    /// A turn finished and nobody has read it.
    pub unread: bool,
    /// No turn, but a background task that is more than a server still runs.
    pub background: bool,
    /// No turn, and only servers left up, on these ports: it waits on the reader.
    pub serving: Vec<u16>,
    /// The listed task that started it, where the selected session did not.
    pub parent: Option<&'a str>,
}

/// A session's unsettled children. Direct ones alone, so each level answers for its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kids {
    pub count: usize,
    pub working: bool,
}

/// The session `item` hangs under: its parent while `held` has it, else the
/// one that adopted it when the parent was settled or deleted.
pub fn tree_parent(item: &SessionIndexItem, held: impl Fn(&str) -> bool) -> Option<&str> {
    let parent = item.parent_session_id.as_deref().filter(|p| !p.is_empty());
    match parent {
        Some(p) if held(p) => Some(p),
        _ => item.adopted_by.as_deref().or(parent),
    }
}

type Rows<'a> = HashMap<&'a str, &'a SessionIndexItem>;

fn unsettled<'a>(items: &[&'a SessionIndexItem]) -> Rows<'a> {
    let live = items.iter().filter(|i| !i.archived);
    live.map(|i| (i.session_id.as_str(), *i)).collect()
}

/// Everything `parent` started, depth first, each level newest *started*
/// first: ordered by when it last moved, a row would jump every time a turn
/// ends. A settled one goes with everything under it, bar what was adopted.
///
/// `also` names more sessions whose children count as the parent's: a bot
/// chat's earlier ones, from before it switched agent.
pub fn rows<'a>(items: &[&'a SessionIndexItem], parent: &'a str, also: &[&'a str], heard: Heard) -> Vec<CrewRow<'a>> {
    let live = unsettled(items);
    let mut under: HashMap<&str, Vec<&'a SessionIndexItem>> = HashMap::new();
    for &item in items {
        // A routine's run is the bot's own scheduled work, not a task to list.
        if item.archived || item.routine_run.is_some() {
            continue;
        }
        if let Some(up) = tree_parent(item, |p| live.contains_key(p)).filter(|p| *p != item.session_id) {
            under.entry(up).or_default().push(item);
        }
    }
    let roots: Vec<&str> = std::iter::once(parent).chain(also.iter().copied()).collect();
    let mut walk = Walk {
        under,
        // A cycle in the index costs a short list rather than a hung redraw.
        seen: roots.iter().copied().collect(),
        heard,
        out: Vec::new(),
    };
    walk.visit(&roots, None);
    walk.out
}

struct Walk<'a, 'h> {
    under: HashMap<&'a str, Vec<&'a SessionIndexItem>>,
    seen: HashSet<&'a str>,
    heard: Heard<'h>,
    out: Vec<CrewRow<'a>>,
}

impl<'a> Walk<'a, '_> {
    fn visit(&mut self, ids: &[&'a str], parent: Option<&'a str>) {
        let mut kids: Vec<&'a SessionIndexItem> = ids
            .iter()
            .filter_map(|id| self.under.get(id))
            .flatten()
            .copied()
            .collect();
        kids.sort_by_key(|i| std::cmp::Reverse(millis(&i.created)));
        for kid in kids {
            if !self.seen.insert(&kid.session_id) {
                continue;
            }
            self.out.push(state(kid, parent, self.heard));
            self.visit(&[&kid.session_id], Some(&kid.session_id));
        }
    }
}

/// Asking is read ahead of status: the server reports a session held behind a
/// card as mid-turn, and is right to, but the reader's question is another one.
fn state<'a>(item: &'a SessionIndexItem, parent: Option<&'a str>, heard: Heard) -> CrewRow<'a> {
    let id = item.session_id.as_str();
    let status = (heard.status)(item);
    let asking = (heard.asking)(id);
    let busy = !asking && status == SessionStatus::InProgress;
    let tasked = !asking && !busy && (heard.tasked)(id);
    let serving = if tasked { (heard.serving)(id) } else { Vec::new() };
    CrewRow {
        item,
        busy,
        asking,
        unread: status == SessionStatus::Completed,
        background: tasked && serving.is_empty(),
        serving,
        parent,
    }
}

/// Each session's unsettled children that `only` lets through. A child asking
/// is not working: it stands still on the reader.
pub fn kids<'a>(
    items: &[&'a SessionIndexItem],
    heard: Heard,
    only: impl Fn(&SessionIndexItem) -> bool,
) -> HashMap<&'a str, Kids> {
    let held = unsettled(items);
    let mut out: HashMap<&str, Kids> = HashMap::new();
    for &item in held.values() {
        let up = tree_parent(item, |p| held.contains_key(p)).filter(|p| *p != item.session_id);
        let Some(up) = up.filter(|_| item.routine_run.is_none() && only(item)) else {
            continue;
        };
        let at = out.entry(up).or_default();
        at.count += 1;
        at.working |= (heard.status)(item) == SessionStatus::InProgress && !(heard.asking)(&item.session_id);
    }
    out
}

/// The pull request a task answers for. A subtask on its parent's branch
/// shares the parent's, whose row carries it.
pub fn own_pr<'p>(
    row: &CrewRow,
    pr_of: impl Fn(&SessionIndexItem) -> Option<&'p PrMark>,
    held: impl Fn(&str) -> Option<&'p SessionIndexItem>,
) -> Option<&'p PrMark> {
    let pr = pr_of(row.item)?;
    let theirs = row.parent.and_then(held).and_then(&pr_of);
    let shared = theirs.is_some_and(|t| t.url == pr.url && t.number == pr.number);
    (!shared).then_some(pr)
}

/// The sessions whose cards the crew column would draw: every row, whatever it
/// is doing. Filtered by asking it would be one step behind the very event
/// being announced, and raise a notice beside the card. None where the column
/// is not `drawn`, since a card nobody can see must announce.
pub fn seen<'a>(rows: &[CrewRow<'a>], drawn: bool) -> Vec<&'a str> {
    let ids = rows.iter().map(|r| r.item.session_id.as_str());
    ids.filter(|_| drawn).collect()
}

pub fn in_sidebar<'a>(
    items: impl IntoIterator<Item = &'a SessionIndexItem>,
    bots: &[Bot],
    all: &[&SessionIndexItem],
) -> Vec<&'a SessionIndexItem> {
    let ids: HashSet<&str> = all.iter().map(|i| i.session_id.as_str()).collect();
    let shown_by_parent = |i: &SessionIndexItem| {
        let up = tree_parent(i, |p| ids.contains(p));
        i.hidden && up.is_some_and(|p| ids.contains(p))
    };
    let mine = items.into_iter().filter(|i| !shown_by_parent(i));
    mine.filter(|i| i.archived || bots::at(bots, &i.cwd).is_none())
        .collect()
}

/// `asking` with every hidden asker's ancestors added. A hidden session has no
/// row, so its card would leave its parent looking idle and nobody told.
pub fn with_hidden_asks<'a>(
    items: &[&'a SessionIndexItem],
    asking: impl IntoIterator<Item = &'a str>,
) -> HashSet<&'a str> {
    let by_id: Rows = items.iter().map(|i| (i.session_id.as_str(), *i)).collect();
    let up = |id: &str| {
        let item = by_id.get(id).filter(|i| i.hidden)?;
        tree_parent(item, |p| by_id.contains_key(p))
    };
    let askers: Vec<&str> = asking.into_iter().collect();
    let mut out: HashSet<&str> = askers.iter().copied().collect();
    for id in askers {
        let mut at = up(id);
        // One already marked stops the walk, a cycle included.
        while let Some(parent) = at.filter(|p| out.insert(p)) {
            at = up(parent);
        }
    }
    out
}

/// What a notice about a session is saying.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Completed,
    PrReady,
    Asking,
}

/// Whether a session's news is left to the session that started it: a hidden
/// one's finish and ready PR are its parent's to report. Only the reader can
/// answer a card.
pub fn left_to_parent(item: Option<&SessionIndexItem>, news: Option<News>) -> bool {
    item.is_some_and(|i| i.hidden) && matches!(news, Some(News::Completed | News::PrReady))
}

/// The hidden sessions `parent` started directly, or adopted: what a settle or
/// a delete carries on to, since nothing else on screen can reach them.
pub fn hidden_children<'a>(
    items: impl IntoIterator<Item = &'a SessionIndexItem>,
    parent: &str,
) -> Vec<&'a SessionIndexItem> {
    let of = |id: &Option<String>| id.as_deref() == Some(parent);
    let ours =
        |i: &&SessionIndexItem| i.hidden && (of(&i.parent_session_id) || of(&i.adopted_by)) && i.session_id != parent;
    items.into_iter().filter(ours).collect()
}

impl Store {
    /// What the sidebar lists of the active side.
    pub fn listed_sessions(&self) -> Vec<&SessionIndexItem> {
        let all: Vec<_> = self.sessions.iter().collect();
        in_sidebar(&self.sessions, &self.bots, &all)
    }

    /// The settled list, by the same rules. `None` until it is read.
    pub fn listed_settled(&self) -> Option<Vec<&SessionIndexItem>> {
        let settled = self.settled.as_ref()?;
        let all: Vec<_> = settled.iter().collect();
        Some(in_sidebar(settled, &self.bots, &all))
    }

    /// Everything `id` started. A bot's chat spans a session for each agent it
    /// has been on, so the earlier ones' tasks are its own.
    pub fn crew_of<'a>(&'a self, id: &'a str) -> Vec<CrewRow<'a>> {
        let bot = self.session(id).and_then(|i| self.bot_at(&i.cwd));
        let ours = |i: &&SessionIndexItem| self.bot_at(&i.cwd).map(|b| &b.id) == bot.map(|b| &b.id);
        let sessions = self.sessions.iter();
        let mut chat: Vec<_> = sessions
            .filter(|i| bot.is_some() && !i.archived && i.routine_run.is_none())
            .filter(ours)
            .collect();
        chat.sort_by_key(|i| millis(&i.created));
        let ids = chat.iter().map(|i| i.session_id.as_str());
        let earlier: Vec<&str> = ids.take_while(|i| *i != id).collect();
        let heard = Heard {
            status: &|i| self.status(i),
            asking: &|id| self.asking(id),
            tasked: &|id| self.tasks.get(id).is_some_and(|t| !t.is_empty()),
            serving: &|id| self.serving.get(id).cloned().unwrap_or_default(),
        };
        let items: Vec<_> = self.sessions.iter().collect();
        rows(&items, id, &earlier, heard)
    }

    /// Hands `f` the live readings a crew's rows are judged by.
    pub fn heard<T>(&self, f: impl FnOnce(Heard) -> T) -> T {
        f(Heard {
            status: &|i| self.status(i),
            asking: &|id| self.asking(id),
            tasked: &|id| self.tasks.contains_key(id),
            serving: &|id| self.serving.get(id).cloned().unwrap_or_default(),
        })
    }

    /// Whether a session may be announced with `space` up. Its done and its
    /// ready pull request are the parent's to report where it is hidden.
    pub fn may_announce(&self, id: &str, news: Option<News>, space: Option<&str>) -> bool {
        let item = self.session(id);
        let path = item.map(|i| i.project_path.as_str());
        !left_to_parent(item, news) && space::allows(&self.projects, space, path)
    }
}

#[cfg(test)]
mod tests;
