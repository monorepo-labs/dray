//! What a row is marked with beyond its own status: the pull request on its
//! branch, and the hidden sessions under it, which have no row of their own
//! (`lib/pr.ts`, `lib/crew.ts`, as far as a row reads them).

use std::collections::{HashMap, HashSet};

use ui_base::dray_core::github::{PrChecksState, PrMark, PrMarkState};
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::icons::lucide;
use ui_base::rune::{Color, Icon};
use ui_base::store::Store;
use ui_base::store::order::Mark;
use ui_base::theme::Theme;

/// The branch a session's work is on, which is what a pull request is matched by.
fn branch(item: &SessionIndexItem) -> Option<String> {
    // A settled sandbox task's checkout is the next task's to move.
    if item.worktree_removed || (item.in_place && item.archived) {
        return item.branch.clone();
    }
    let own = || item.worktree_name.as_ref().map(|name| format!("worktree-{name}"));
    item.branch.clone().or_else(own)
}

pub fn pull<'a>(store: &'a Store, item: &SessionIndexItem) -> Option<&'a PrMark> {
    store.marks.get(&item.project_path)?.get(&branch(item)?)
}

/// As far as the order of the list cares.
pub fn standing(pr: &PrMark) -> Mark {
    match pr.state {
        PrMarkState::Merged => Mark::Merged,
        PrMarkState::Open => Mark::Open {
            checks_running: running(pr),
        },
    }
}

pub fn running(pr: &PrMark) -> bool {
    matches!(pr.checks_state, PrChecksState::Running)
}

/// A pull request as a row draws it (`PrStateIcon.tsx`).
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Pull {
    pub number: u64,
    merged: bool,
    draft: bool,
    /// Only while it is open: a merged one's checks are history.
    failing: bool,
}

impl Pull {
    pub fn read(pr: &PrMark) -> Pull {
        let merged = matches!(pr.state, PrMarkState::Merged);
        Pull {
            number: pr.number,
            merged,
            draft: pr.is_draft,
            failing: !merged && matches!(pr.checks_state, PrChecksState::Failing),
        }
    }

    pub fn icon(&self) -> &'static Icon {
        match (self.merged, self.draft) {
            (true, _) => &lucide::GIT_MERGE,
            (_, true) => &lucide::GIT_PULL_REQUEST_DRAFT,
            _ => &lucide::GIT_PULL_REQUEST,
        }
    }

    pub fn ink(&self, look: &Theme) -> Color {
        match (self.failing, self.merged, self.draft) {
            (true, ..) => look.c.destructive,
            (_, true, _) => look.c.accent_merged,
            (.., true) => look.c.muted_foreground,
            _ => look.c.accent_add,
        }
    }

    pub fn label(&self) -> String {
        let state = match (self.merged, self.draft) {
            (true, _) => "Merged",
            (_, true) => "Draft",
            _ => "Open",
        };
        let checks = if self.failing { ", checks failing" } else { "" };
        format!("{state}{checks}")
    }
}

/// What hidden sessions say on the rows above them.
#[derive(Default)]
pub struct Under {
    /// Asking, or over a hidden session that is.
    pub asking: HashSet<String>,
    /// Has a hidden subtask at work.
    pub working: HashSet<String>,
}

/// The session `item` hangs under: its parent while that is here, else the one
/// that adopted it when the parent was settled or deleted.
fn tree_parent<'a>(item: &'a SessionIndexItem, held: impl Fn(&str) -> bool) -> Option<&'a str> {
    let parent = item.parent_session_id.as_deref();
    let adopted = item.adopted_by.as_deref();
    parent.filter(|p| held(p)).or(adopted).or(parent)
}

pub fn under(store: &Store) -> Under {
    let all = || store.sessions.iter().chain(store.settled.iter().flatten());
    let asking = all().map(|i| i.session_id.as_str()).filter(|id| store.asking(id));
    read_under(&store.sessions, asking.map(Into::into).collect(), &|i| store.status(i))
}

fn read_under(
    items: &[SessionIndexItem],
    asking: HashSet<String>,
    status: &dyn Fn(&SessionIndexItem) -> SessionStatus,
) -> Under {
    let by_id: HashMap<&str, &SessionIndexItem> = items.iter().map(|i| (i.session_id.as_str(), i)).collect();
    let live = |id: &str| by_id.get(id).is_some_and(|i| !i.archived);
    let mut working = HashSet::new();
    for item in items
        .iter()
        .filter(|i| i.hidden && !i.archived && i.routine_run.is_none())
    {
        // One standing on a card is not at work: it waits on the reader.
        let busy = status(item) == SessionStatus::InProgress && !asking.contains(&item.session_id);
        if let Some(parent) = tree_parent(item, live).filter(|p| busy && *p != item.session_id) {
            working.insert(parent.to_string());
        }
    }
    let mut lit = asking.clone();
    for id in &asking {
        let mut at = by_id.get(id.as_str()).copied();
        // A parent already lit stops the walk, so a cycle ends too.
        while let Some(item) = at.filter(|i| i.hidden) {
            let Some(up) = tree_parent(item, |p| by_id.contains_key(p)).filter(|up| !lit.contains(*up)) else {
                break;
            };
            lit.insert(up.to_string());
            at = by_id.get(up).copied();
        }
    }
    Under { asking: lit, working }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::store::fixture::session;

    fn item(id: &str, parent: Option<&str>, hidden: bool) -> SessionIndexItem {
        let mut item = session(id, id, "2026-01-01T00:00:00Z");
        item.parent_session_id = parent.map(Into::into);
        item.hidden = hidden;
        item
    }

    fn sorted(set: &HashSet<String>) -> Vec<&str> {
        let mut out: Vec<&str> = set.iter().map(String::as_str).collect();
        out.sort();
        out
    }

    fn read(items: &[SessionIndexItem], asking: &[&str], busy: &[&str]) -> Under {
        let asking = asking.iter().map(|s| s.to_string()).collect();
        read_under(items, asking, &|i| match busy.contains(&i.session_id.as_str()) {
            true => SessionStatus::InProgress,
            false => i.status,
        })
    }

    /// `kidsByParent`, as the sidebar asks it: hidden children alone.
    #[test]
    fn a_hidden_child_mid_turn_marks_its_parent() {
        let mut settled = item("c3", Some("t2"), true);
        settled.archived = true;
        let mut routine = item("r", Some("t2"), true);
        routine.routine_run = Some("routine".into());
        let items = [
            item("t1", None, false),
            item("c1", Some("t1"), true),
            item("c2", Some("t1"), true),
            item("t2", None, false),
            settled,
            routine,
            item("shown", Some("t3"), false),
            item("t3", None, false),
        ];
        let under = read(&items, &[], &["c2", "c3", "r", "shown"]);
        assert_eq!(sorted(&under.working), ["t1"]);
    }

    #[test]
    fn a_child_standing_on_a_card_is_not_working() {
        let items = [item("t", None, false), item("c", Some("t"), true)];
        assert!(read(&items, &["c"], &["c"]).working.is_empty());
    }

    #[test]
    fn a_child_of_a_settled_parent_counts_under_what_adopted_it() {
        let mut parent = item("t", Some("bot"), false);
        parent.archived = true;
        let mut child = item("c", Some("t"), true);
        child.adopted_by = Some("bot".into());
        let items = [item("bot", None, false), parent, child];
        assert_eq!(sorted(&read(&items, &[], &["c"]).working), ["bot"]);
    }

    /// `withHiddenAsks`.
    #[test]
    fn a_hidden_asker_lights_its_parents_and_no_one_elses() {
        let items = [
            item("a", None, false),
            item("mid", Some("a"), true),
            item("sub", Some("mid"), true),
            item("b", None, false),
            item("shown", Some("b"), false),
        ];
        assert_eq!(sorted(&read(&items, &["sub"], &[]).asking), ["a", "mid", "sub"]);
        assert_eq!(sorted(&read(&items, &["shown"], &[]).asking), ["shown"]);
    }

    #[test]
    fn hidden_sessions_in_a_ring_end() {
        let items = [item("a", Some("b"), true), item("b", Some("a"), true)];
        assert_eq!(sorted(&read(&items, &["a"], &[]).asking), ["a", "b"]);
    }

    #[test]
    fn a_branch_is_the_record_then_the_worktrees_own() {
        let mut item = item("a", None, false);
        assert_eq!(branch(&item), None);
        item.worktree_name = Some("fix".into());
        assert_eq!(branch(&item).as_deref(), Some("worktree-fix"));
        item.branch = Some("feat".into());
        assert_eq!(branch(&item).as_deref(), Some("feat"));
        // Settled in the project's own checkout: the record still says whose work it was.
        item.worktree_name = None;
        item.archived = true;
        assert_eq!(branch(&item).as_deref(), Some("feat"));
        item.worktree_name = Some("fix".into());
        item.branch = None;
        item.worktree_removed = true;
        assert_eq!(branch(&item), None);
    }

    #[test]
    fn a_mark_says_failing_only_while_it_is_open() {
        let mark = |state: &str, draft: bool, checks: &str| {
            let pr: PrMark = serde_json::from_value(ui_base::json!({
                "number": 7, "url": "", "headRefName": "b", "isDraft": draft,
                "state": state, "checksState": checks,
            }))
            .unwrap();
            Pull::read(&pr).label()
        };
        assert_eq!(mark("OPEN", false, "CLEAR"), "Open");
        assert_eq!(mark("OPEN", true, "FAILING"), "Draft, checks failing");
        assert_eq!(mark("MERGED", false, "FAILING"), "Merged");
    }
}
