//! Which tasks a prompt may name with `&` (`composerSessions` in `App.tsx`).

use std::collections::{HashMap, HashSet};

use dray_core::store::SessionIndexItem;
use ui_store::place::is_no_project;
use ui_store::time::millis;

use crate::App;

/// The tasks a `&` may name: a bot's own in its chat, else those of the same
/// project that this space shows.
///
/// `session` is the one the composer writes to, `cwd` where its agent runs.
pub fn taggable<'a>(app: &'a App, session: Option<&str>, cwd: Option<&str>) -> Vec<&'a SessionIndexItem> {
    let store = &app.store;
    if let Some(folder) = cwd.filter(|cwd| store.bot_at(cwd).is_some()) {
        return crew(&store.sessions, folder).into_iter().filter(|s| !s.aside).collect();
    }
    let own = session.and_then(|id| store.session(id));
    let project = own.map(|s| s.project_path.as_str()).or(cwd);
    let project = project.map(|path| project_key(app, path));
    let space = active_space(app);
    let sessions = store.sessions.iter();
    sessions
        .filter(|s| {
            let path = &s.project_path;
            let ours = project.is_none_or(|p| p == project_key(app, path));
            ours && space.is_none_or(|space| projectless(path) || space_of(app, path) == Some(space))
        })
        .collect()
}

/// A task's scratch folder, or a new task's pick of no project.
fn projectless(path: &str) -> bool {
    dray_proto::is_scratch_path(path) || is_no_project(path)
}

/// What groups the checkouts of one repository. Every folder of no project is
/// one project between them.
fn project_key<'a>(app: &'a App, path: &'a str) -> &'a str {
    if projectless(path) {
        return "";
    }
    let project = app.store.projects.iter().find(|p| same_path(&p.path, path));
    project.map_or(path, |p| p.remote.as_deref().unwrap_or(&p.path))
}

/// The space `path`'s project is filed in: its own, or a sibling checkout's.
fn space_of<'a>(app: &'a App, path: &str) -> Option<&'a str> {
    let projects = &app.store.projects;
    let own = projects.iter().find(|p| same_path(&p.path, path))?;
    let key = project_key(app, path);
    let mut siblings = projects.iter().filter(|p| project_key(app, &p.path) == key);
    own.space
        .as_deref()
        .or_else(|| siblings.find_map(|p| p.space.as_deref()))
}

/// The space being looked at. One since removed is every project.
fn active_space(app: &App) -> Option<&str> {
    let stored = app.prefs.str("ade.space").filter(|s| !s.is_empty())?;
    let declared = app.prefs.get("ade.spaces").and_then(|s| s.as_array());
    let named = declared.is_some_and(|all| all.iter().any(|s| s.as_str() == Some(stored)));
    let filed = || app.store.projects.iter().any(|p| p.space.as_deref() == Some(stored));
    (named || filed()).then_some(stored)
}

/// Everything a bot's chat started, at any depth: each under its parent, newest
/// first.
fn crew<'a>(sessions: &'a [SessionIndexItem], folder: &str) -> Vec<&'a SessionIndexItem> {
    let live: HashSet<&str> = sessions
        .iter()
        .filter(|s| !s.archived)
        .map(|s| s.session_id.as_str())
        .collect();
    let mut kids: HashMap<&str, Vec<&SessionIndexItem>> = HashMap::new();
    for s in sessions.iter().filter(|s| !s.archived && s.routine_run.is_none()) {
        let parent = s.parent_session_id.as_deref();
        let parent = parent
            .filter(|p| live.contains(p))
            .or(s.adopted_by.as_deref())
            .or(parent);
        if let Some(parent) = parent {
            kids.entry(parent).or_default().push(s);
        }
    }
    let chats = sessions
        .iter()
        .filter(|s| s.routine_run.is_none() && same_path(&s.cwd, folder));
    let chats: Vec<_> = chats.map(|s| s.session_id.as_str()).collect();
    // Also what keeps a loop in the index from hanging the walk.
    let mut seen: HashSet<&str> = chats.iter().copied().collect();
    let newest_last = |mut of: Vec<&'a SessionIndexItem>| {
        of.sort_by_key(|s| millis(&s.created));
        of
    };
    let mut out = Vec::new();
    let mut next = newest_last(chats.iter().filter_map(|id| kids.remove(id)).flatten().collect());
    while let Some(s) = next.pop() {
        if seen.insert(&s.session_id) {
            out.push(s);
            next.extend(newest_last(kids.remove(s.session_id.as_str()).unwrap_or_default()));
        }
    }
    out
}

fn same_path(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}
