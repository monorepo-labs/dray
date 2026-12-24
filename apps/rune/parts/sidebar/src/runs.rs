//! What the list draws, run by run: the split groups, `ui_store::order`'s
//! stages, a history by project, or the drafts (`sessionGroups` and
//! `placeDrafts` in `Sidebar.tsx`). The step chords walk the same runs.

use std::collections::HashSet;

use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::order::{Group, Live, Row, Stage, live_groups, rows};
use ui_base::{App, DraftRow};

use crate::marks::{pull, standing};
use crate::scope::Scope;
use crate::{drafts, state};

pub enum Run<'a> {
    /// Tasks opened side by side, by the group's number.
    Split(u64, Vec<Row<'a>>),
    Pinned(Vec<Row<'a>>),
    Stage(Stage, Vec<Row<'a>>),
    Project(String, Vec<Row<'a>>),
    Drafts(String, Vec<&'a DraftRow>),
}

impl<'a> Run<'a> {
    pub fn rows(&self) -> &[Row<'a>] {
        match self {
            Run::Split(_, rows) | Run::Pinned(rows) | Run::Stage(_, rows) | Run::Project(_, rows) => rows,
            Run::Drafts(..) => &[],
        }
    }

    pub fn drafts(&self) -> &[&'a DraftRow] {
        match self {
            Run::Drafts(_, drafts) => drafts,
            _ => &[],
        }
    }

    /// The project a heading over it names and starts a task in.
    pub fn project(&self) -> Option<&str> {
        match self {
            Run::Project(path, _) | Run::Drafts(path, _) => Some(path),
            _ => None,
        }
    }

    pub fn key(&self) -> String {
        match self {
            Run::Split(id, _) => format!("group {id}"),
            Run::Pinned(_) => "pinned".into(),
            Run::Stage(stage, _) => format!("stage {stage:?}"),
            Run::Project(path, _) => format!("project {path}"),
            Run::Drafts(path, _) => format!("drafts {path}"),
        }
    }

    fn cut(&mut self, left: usize) {
        match self {
            Run::Split(_, rows) | Run::Pinned(rows) | Run::Stage(_, rows) | Run::Project(_, rows) => {
                rows.truncate(left)
            }
            Run::Drafts(..) => {}
        }
    }
}

/// Tasks the reader put side by side, read off what the splits part saves.
struct Split {
    id: u64,
    /// Grid order: left to right, top to bottom.
    members: Vec<String>,
}

/// The groups of the space on screen, less the members no longer in it. One
/// left with a single member is not a group. A member with no row of its own, a
/// bot's chat, counts as well: the grid holds it. The project filter and the
/// search have no say: they narrow a group's rows, not what the grid holds.
fn splits(app: &App) -> Vec<Split> {
    let scope = Scope::of(app);
    let held = app.store.sessions.iter().filter(|i| scope.in_space(&i.project_path));
    let held: HashSet<&str> = held.map(|i| i.session_id.as_str()).collect();
    let saved = app.prefs.get("ade.splitGroups").and_then(|v| v.as_array());
    let read = |group: &ui_base::Value| {
        let columns = group["columns"].as_array()?;
        let members = columns.iter().flat_map(|c| c.as_array().into_iter().flatten());
        let members = members.filter_map(|m| m.as_str());
        let members: Vec<String> = members.filter(|m| held.contains(m)).map(Into::into).collect();
        let here = group["space"].as_str() == scope.space.as_deref();
        (here && members.len() > 1).then_some(Split {
            id: group["id"].as_u64()?,
            members,
        })
    };
    saved.into_iter().flatten().filter_map(read).collect()
}

/// Whether any group is drawn, which is what its chord is taught for.
pub fn has_splits(app: &App) -> bool {
    !splits(app).is_empty()
}

/// The drafts are up in place of the tasks.
pub fn drafts_shown(app: &App) -> bool {
    state(app).drafts_shown
}

/// The settled list is up: asked for, and landed.
pub fn settled_shown(app: &App) -> bool {
    !drafts_shown(app) && state(app).settled && app.store.settled.is_some()
}

/// What is typed in the search field, trimmed.
pub fn query(app: &App) -> &str {
    state(app).search.as_ref().map_or("", |e| e.text.trim())
}

fn matches(text: &str, query: &str) -> bool {
    query.is_empty() || text.to_lowercase().contains(&query.to_lowercase())
}

/// The tasks this view, the filter and the search leave.
pub fn items(app: &App) -> Vec<&SessionIndexItem> {
    let (scope, query) = (Scope::of(app), query(app));
    let mut items = match settled_shown(app) {
        true => settled_items(app),
        false => app.store.listed_sessions(),
    };
    items.retain(|i| scope.shows(&i.project_path) && matches(&i.title, query));
    items
}

/// The history, less a hidden one whose parent is in it.
fn settled_items(app: &App) -> Vec<&SessionIndexItem> {
    let settled = app.store.settled.as_deref().unwrap_or_default();
    let held: HashSet<&str> = settled.iter().map(|i| i.session_id.as_str()).collect();
    let parent = |i: &SessionIndexItem| {
        let up = [&i.parent_session_id, &i.adopted_by];
        up.into_iter().flatten().any(|p| held.contains(p.as_str()))
    };
    settled.iter().filter(|i| !(i.hidden && parent(i))).collect()
}

/// Every run now up, in the order it is drawn, whole.
pub fn runs(app: &App) -> Vec<Run<'_>> {
    if drafts_shown(app) {
        return place_drafts(&shown_drafts(app), &Scope::of(app));
    }
    task_runs(app)
}

/// The same, less the drafts: what the group chords step, whatever is up.
pub fn task_runs(app: &App) -> Vec<Run<'_>> {
    let items = items(app);
    if settled_shown(app) {
        return project_runs(&items, &Scope::of(app));
    }
    let live = Live {
        status: &|i| app.store.status(i),
        asking: &|id| app.store.asking_below(id),
        mark: &|i| pull(app, i).map(standing),
        now: app.now,
    };
    live_runs(&items, &splits(app), &live)
}

/// The drafts the filter and the search leave.
fn shown_drafts(app: &App) -> Vec<&DraftRow> {
    let (scope, query) = (Scope::of(app), query(app));
    let mut drafts: Vec<&DraftRow> = drafts(app).iter().collect();
    drafts.retain(|d| scope.shows(project_of(d)) && matches(&d.title, query));
    drafts
}

/// A split group leads as a run of its own, its members nowhere else. Rows
/// only: a member's children stay in the list, since they are not in the grid.
fn live_runs<'a>(items: &[&'a SessionIndexItem], splits: &[Split], live: &Live) -> Vec<Run<'a>> {
    let member = |id: &str| splits.iter().any(|s| s.members.iter().any(|m| m == id));
    let mut out: Vec<Run> = Vec::new();
    for split in splits {
        let held = split
            .members
            .iter()
            .filter_map(|m| items.iter().find(|i| i.session_id == *m));
        let row = |item: &&'a SessionIndexItem| Row {
            item,
            depth: 0,
            guides: Vec::new(),
            opens: false,
        };
        let rows: Vec<Row> = held.map(row).collect();
        if !rows.is_empty() {
            out.push(Run::Split(split.id, rows));
        }
    }
    let rest: Vec<_> = items.iter().copied().filter(|i| !member(&i.session_id)).collect();
    out.extend(live_groups(&rest, live).into_iter().map(|group| match group {
        Group::Pinned(rows) => Run::Pinned(rows),
        Group::Stage(stage, rows) => Run::Stage(stage, rows),
        Group::Project(path, rows) => Run::Project(path.into(), rows),
    }));
    out
}

/// One run per project in the project list's own order, a project no longer
/// attached after the rest. Checkouts of one repo share a run.
fn project_runs<'a>(items: &[&'a SessionIndexItem], scope: &Scope) -> Vec<Run<'a>> {
    let mut runs: Vec<(String, Vec<Row<'a>>)> = Vec::new();
    let mut at = 0;
    for row in rows(items) {
        // The root's: a spawned session stays under its parent whatever repo it ran in.
        if row.depth == 0 {
            let path = scope.lead_path(&row.item.project_path);
            at = runs.iter().position(|(p, _)| *p == path).unwrap_or_else(|| {
                runs.push((path, Vec::new()));
                runs.len() - 1
            });
        }
        runs[at].1.push(row);
    }
    runs.sort_by_key(|(path, _)| scope.rank(path));
    runs.into_iter().map(|(path, rows)| Run::Project(path, rows)).collect()
}

fn project_of(draft: &DraftRow) -> &str {
    draft.project.as_deref().unwrap_or_default()
}

/// One run of drafts per project, newest first, in the project list's order.
fn place_drafts<'a>(drafts: &[&'a DraftRow], scope: &Scope) -> Vec<Run<'a>> {
    let mut newest = drafts.to_vec();
    newest.sort_by(|a, b| b.created.cmp(&a.created));
    let mut runs: Vec<(String, Vec<&'a DraftRow>)> = Vec::new();
    for draft in newest {
        let path = scope.lead_path(project_of(draft));
        match runs.iter_mut().find(|(p, _)| *p == path) {
            Some((_, run)) => run.push(draft),
            None => runs.push((path, vec![draft])),
        }
    }
    runs.sort_by_key(|(path, _)| scope.rank(path));
    runs.into_iter().map(|(path, run)| Run::Drafts(path, run)).collect()
}

pub fn count(runs: &[Run]) -> usize {
    runs.iter().map(|r| r.rows().len()).sum()
}

/// The first `limit` rows, in whole runs and one cut one.
pub fn window(runs: Vec<Run>, limit: usize) -> Vec<Run> {
    let mut left = limit;
    let mut out = Vec::new();
    for mut run in runs {
        if left == 0 {
            break;
        }
        run.cut(left);
        left -= run.rows().len();
        out.push(run);
    }
    out
}

/// What a step of `delta` lands on. Off the bottom is the top again; the top
/// holds, since going up past the newest reads as a mistake. With nothing
/// selected either way enters at the top.
pub fn step(at: Option<usize>, len: usize, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match at {
        None => 0,
        Some(at) if delta > 0 => (at + delta as usize) % len,
        Some(at) => at.saturating_sub(delta.unsigned_abs()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::dray_core::store::SessionStatus;
    use ui_base::store::fixture::{project, session};
    use ui_base::store::time::millis;

    fn item(id: &str, modified: &str, parent: Option<&str>, path: &str) -> SessionIndexItem {
        let mut item = session(id, id, modified);
        item.parent_session_id = parent.map(Into::into);
        item.project_path = path.into();
        item
    }

    fn on(id: &str, day: u32) -> SessionIndexItem {
        item(id, &format!("2026-01-{day:02}T00:00:00Z"), None, "/repo")
    }

    fn pin(mut item: SessionIndexItem) -> SessionIndexItem {
        item.pinned = true;
        item
    }

    fn shape(runs: &[Run]) -> Vec<String> {
        let ids = |r: &Run| {
            let rows = r.rows().iter().map(|r| r.item.session_id.as_str());
            rows.chain(r.drafts().iter().map(|d| d.id.as_str()))
                .collect::<Vec<_>>()
                .join(" ")
        };
        runs.iter().map(|r| format!("{}: {}", r.key(), ids(r))).collect()
    }

    fn live(items: &[SessionIndexItem], splits: &[Split], asking: &[&str], done: &[&str]) -> Vec<String> {
        let live = Live {
            status: &|i| match done.contains(&i.session_id.as_str()) {
                true => SessionStatus::Completed,
                false => i.status,
            },
            asking: &|id| asking.contains(&id),
            mark: &|_| None,
            now: millis("2026-01-05T00:00:00Z"),
        };
        shape(&live_runs(&items.iter().collect::<Vec<_>>(), splits, &live))
    }

    fn split(id: u64, members: &[&str]) -> Split {
        let members = members.iter().map(|m| m.to_string()).collect();
        Split { id, members }
    }

    /// `split groups` and `sessionUnits` in `sessionOrder.test.ts`.
    #[test]
    fn a_split_group_leads_in_grid_order_and_its_members_are_nowhere_else() {
        let items = [
            pin(on("pinned-member", 3)),
            on("newer", 3),
            on("older", 2),
            item("child", "2026-01-04T00:00:00Z", Some("older"), "/repo"),
        ];
        let split = [split(2, &["older", "pinned-member"])];
        assert_eq!(
            live(&items, &split, &[], &[]),
            ["group 2: older pinned-member", "stage Idle: child newer"]
        );
    }

    #[test]
    fn a_member_that_is_gone_is_skipped_and_so_is_a_group_left_with_none() {
        let items = [on("a", 4)];
        let splits = [split(1, &["gone", "a"]), split(2, &["x", "y"])];
        assert_eq!(live(&items, &splits, &[], &[]), ["group 1: a"]);
    }

    #[test]
    fn a_split_group_and_the_pins_are_steps_of_their_own() {
        let items = [pin(on("kept", 4)), on("a", 3), on("b", 3)];
        assert_eq!(
            live(&items, &[split(1, &["a", "b"])], &[], &[]),
            ["group 1: a b", "pinned: kept"]
        );
    }

    #[test]
    fn stages_are_steps_across_projects() {
        let items = [
            on("idle", 4),
            on("done", 3),
            on("ask", 2),
            item("elsewhere", "2026-01-05T00:00:00Z", None, "/other"),
        ];
        assert_eq!(
            live(&items, &[], &["ask"], &["done"]),
            ["stage Asking: ask done", "stage Idle: elsewhere idle"]
        );
    }

    #[test]
    fn a_history_steps_by_project_whatever_machine_a_checkout_is_on() {
        let mut here = project("/a");
        here.remote = Some("github.com/a/a".into());
        let mut there = project("dray://box/srv/a");
        there.remote = here.remote.clone();
        let mut app = App::bare();
        app.store.projects = vec![here, project("/b"), there];
        let items = [
            item("far", "2026-01-04T00:00:00Z", None, "dray://box/srv/a"),
            item("b", "2026-01-03T00:00:00Z", None, "/b"),
            item("near", "2026-01-02T00:00:00Z", None, "/a"),
            item("gone", "2026-01-05T00:00:00Z", None, "/gone"),
            item("kid", "2026-01-01T00:00:00Z", Some("b"), "/a"),
        ];
        assert_eq!(
            shape(&project_runs(&items.iter().collect::<Vec<_>>(), &Scope::of(&app))),
            ["project /a: far near", "project /b: b kid", "project /gone: gone"]
        );
    }

    /// `placeDrafts`, as the drafts view asks it: with no tasks among them.
    #[test]
    fn drafts_go_under_their_project_newest_first_and_an_unattached_one_last() {
        let draft = |id: &str, path: &str, created: &str| DraftRow {
            id: id.into(),
            title: String::new(),
            project: Some(path.into()),
            created: created.into(),
        };
        let drafts = [
            draft("x", "/gone", "2026-10-03"),
            draft("old", "/b", "2026-09-01"),
            draft("new", "/b", "2026-09-02"),
            draft("a", "/a", "2026-08-01"),
        ];
        let mut app = App::bare();
        app.store.projects = ["/a", "/b", "/c"].map(project).to_vec();
        assert_eq!(
            shape(&place_drafts(&drafts.iter().collect::<Vec<_>>(), &Scope::of(&app))),
            ["drafts /a: a", "drafts /b: new old", "drafts /gone: x"]
        );
    }

    /// `filterSessions`.
    #[test]
    fn a_search_is_a_substring_in_any_case() {
        assert!(matches("Fix the parser", "PaRsEr"));
        assert!(matches("PARSER rewrite", "parser"));
        assert!(matches("anything", ""));
        assert!(!matches("Sidebar search", "codex"));
    }

    #[test]
    fn a_search_narrows_before_anything_is_grouped() {
        let mut app = App::bare();
        app.part_mut::<crate::State>().search = Some(ui_base::rune::TextEdit::new("  parser "));
        let titled = |id: &str, title: &str, parent: Option<&str>| {
            let mut item = item(id, "2026-01-01T00:00:00Z", parent, "/repo");
            item.title = title.into();
            item
        };
        app.store.sessions = vec![
            pin(titled("kept", "Fix the parser", None)),
            pin(titled("gone", "Ship v2", None)),
            titled("child", "parser rewrite", Some("gone")),
        ];
        app.store.listed = true;
        let found = runs(&app);
        assert_eq!(shape(&found), ["pinned: kept", "stage Idle: child"]);
        assert_eq!(found[1].rows()[0].depth, 0);
    }

    #[test]
    fn a_match_whose_parent_or_pin_was_left_out_stands_on_its_own() {
        let mut app = App::bare();
        app.part_mut::<crate::State>().settled = true;
        app.part_mut::<crate::State>().search = Some(ui_base::rune::TextEdit::new("parser"));
        let titled = |id: &str, title: &str, parent: Option<&str>, path: &str| {
            let mut item = item(id, "2026-01-01T00:00:00Z", parent, path);
            item.title = title.into();
            item
        };
        app.store.settled = Some(vec![
            pin(titled("gone", "Ship v2", None, "/a")),
            titled("child", "Fix the parser", Some("gone"), "/a"),
            titled("other", "Sidebar search", None, "/b"),
        ]);
        let found = runs(&app);
        assert_eq!(shape(&found), ["project /a: child"]);
        assert_eq!(found[0].rows()[0].depth, 0);
    }

    /// `inSidebar` in `crew.test.ts`, over the history.
    #[test]
    fn a_settled_hidden_child_stays_out_of_the_history_and_a_bots_old_chat_is_in_it() {
        let mut app = App::bare();
        app.part_mut::<crate::State>().settled = true;
        let hidden = |id: &str, parent: &str| {
            let mut item = item(id, "2026-01-01T00:00:00Z", Some(parent), "/repo");
            item.hidden = true;
            item
        };
        let bot = ui_base::json!([{ "id": "b", "name": "Ops", "path": "/h/bots/b", "created": "" }]);
        app.store.land_bots(bot);
        let mut chat = on("chat", 1);
        chat.cwd = "/h/bots/b".into();
        let mut adopted = hidden("sub", "gone");
        adopted.adopted_by = Some("a".into());
        let settled = vec![
            on("a", 2),
            hidden("review", "a"),
            hidden("orphan", "gone"),
            adopted,
            chat,
        ];
        app.store.settled = Some(settled);
        let ids: Vec<&str> = items(&app).iter().map(|i| i.session_id.as_str()).collect();
        assert_eq!(ids, ["a", "orphan", "chat"]);
    }

    #[test]
    fn a_group_is_what_is_left_of_it_in_this_space_whatever_is_searched() {
        let mut app = App::bare();
        app.store.sessions = vec![on("a", 1), on("b", 2), on("c", 3)];
        let groups = ui_base::json!([
            { "id": 1, "space": null, "columns": [["a"], ["settled", "b"]] },
            { "id": 2, "space": null, "columns": [["c"], ["settled"]] },
        ]);
        app.prefs.set("ade.splitGroups", groups);
        let held = |app: &App| -> Vec<Vec<String>> { splits(app).into_iter().map(|s| s.members).collect() };
        assert_eq!(held(&app), [["a", "b"]]);
        app.part_mut::<crate::State>().search = Some(ui_base::rune::TextEdit::new("nothing"));
        assert_eq!(held(&app), [["a", "b"]]);
    }

    /// `splitGroups` in `App.tsx` counts every session held, not the rows drawn.
    #[test]
    fn a_task_beside_a_bots_chat_is_still_a_group() {
        let mut app = App::bare();
        app.part_mut::<crate::State>();
        let mut chat = on("chat", 1);
        chat.cwd = "/h/bots/b".into();
        app.store
            .land_bots(ui_base::json!([{ "id": "b", "name": "Ops", "path": "/h/bots/b", "created": "" }]));
        app.store.sessions = vec![chat, on("task", 2), on("other", 3)];
        let groups = ui_base::json!([{ "id": 1, "space": null, "columns": [["chat"], ["task"]] }]);
        app.prefs.set("ade.splitGroups", groups);
        assert_eq!(shape(&runs(&app)), ["group 1: task", "stage Idle: other"]);
    }

    #[test]
    fn a_window_is_a_prefix_and_cuts_one_run_at_most() {
        let items: Vec<_> = (1..=5).map(|n| on(&format!("s{n}"), n)).collect();
        let mut more = items.clone();
        more.iter_mut().skip(3).for_each(|i| i.project_path = "/z".into());
        let mut app = App::bare();
        app.store.projects = ["/repo", "/z"].map(project).to_vec();
        let whole = || project_runs(&more.iter().collect::<Vec<_>>(), &Scope::of(&app));
        assert_eq!(shape(&window(whole(), 2)), ["project /repo: s3 s2"]);
        assert_eq!(
            shape(&window(whole(), 4)),
            ["project /repo: s3 s2 s1", "project /z: s5"]
        );
        assert_eq!(count(&window(whole(), 40)), 5);
    }

    #[test]
    fn a_step_wraps_at_the_bottom_and_holds_at_the_top() {
        assert_eq!(step(None, 3, -1), Some(0));
        assert_eq!(step(Some(2), 3, 1), Some(0));
        assert_eq!(step(Some(0), 3, -1), Some(0));
        assert_eq!(step(Some(1), 3, -2), Some(0));
        assert_eq!(step(None, 0, 1), None);
    }
}
