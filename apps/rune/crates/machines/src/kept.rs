//! Each remote's last known lists, kept on disk by the connection so its rows
//! outlive a restart while it cannot be reached (#871). A server taken off the
//! list or turned off takes its rows with it; one merely unreachable keeps them.

use std::collections::{BTreeMap, HashMap, HashSet};

use dray_core::bots::{Bot, BotPreview};
use dray_core::projects::Project;
use dray_core::servers::LOCAL;
use dray_core::store::{SessionIndexItem, SessionStatus};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::Host;
use crate::servers::Servers;
use ui_wire::{Wire, server_of_path as server_of};

/// One remote's file, as the React app writes and reads it too.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerCache {
    /// The live side.
    #[serde(skip_serializing_if = "Option::is_none")]
    sessions: Option<Vec<SessionIndexItem>>,
    /// The settled one.
    #[serde(skip_serializing_if = "Option::is_none")]
    archived: Option<Vec<SessionIndexItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    projects: Option<Vec<Project>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bots: Option<Vec<Bot>>,
    /// Each bot chat's inbox row as last read, by session.
    #[serde(skip_serializing_if = "Option::is_none")]
    previews: Option<BTreeMap<String, BotPreview>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gh_login: Option<Value>,
}

/// What a session's PR was last seen as, for the row kept of it.
#[derive(Clone, Debug, PartialEq)]
pub struct SeenPr {
    pub open: bool,
    /// Its GitHub repo, as `gh --repo` takes it.
    pub repo: Option<String>,
}

/// `None` where the PR has not been read this run, `Some(None)` where there is
/// none.
pub type PrOf<'a> = &'a dyn Fn(&SessionIndexItem) -> Option<Option<SeenPr>>;

#[derive(Default)]
pub struct Kept {
    /// By server, then whether it is the settled side.
    index: HashMap<(String, bool), Vec<SessionIndexItem>>,
    projects: HashMap<String, Vec<Project>>,
    bots: HashMap<String, Vec<Bot>>,
    previews: HashMap<String, BTreeMap<String, BotPreview>>,
    /// Each server's `gh` login as last heard, null signed out: who a merge made
    /// here for one of its tasks must match while it is down.
    pub logins: HashMap<String, Value>,
    listed: HashSet<String>,
    projected: HashSet<String>,
    /// Each row as last kept, since one fresh from its server carries neither
    /// `prOpen` nor `prRepo`.
    before: HashMap<String, SessionIndexItem>,
    writes: HashMap<String, Write>,
}

#[derive(Default)]
struct Write {
    written: String,
    out: bool,
    next: Option<ServerCache>,
}

impl Kept {
    /// Takes what is on disk. A read that already landed this run is newer.
    pub fn seed(&mut self, caches: Value, wire: &Wire) {
        let Value::Object(caches) = caches else { return };
        for (id, mut cache) in caches.into_iter().filter(|(_, c)| c.is_object()) {
            if let Some(projects) = rows(&mut cache, "projects") {
                self.projects.entry(id.clone()).or_insert(projects);
            }
            if let Some(bots) = rows(&mut cache, "bots") {
                self.bots.entry(id.clone()).or_insert(bots);
            }
            if let Ok(previews) = serde_json::from_value(cache["previews"].take()) {
                self.previews.entry(id.clone()).or_insert(previews);
            }
            if let Some(login) = cache.get_mut("ghLogin") {
                self.logins.entry(id.clone()).or_insert(login.take());
            }
            for (settled, key) in [(false, "sessions"), (true, "archived")] {
                let Some(items) = rows::<SessionIndexItem>(&mut cache, key) else {
                    continue;
                };
                if !settled {
                    let before = items.iter().map(|i| (i.session_id.clone(), i.clone()));
                    self.before.extend(before);
                }
                if self.index.contains_key(&(id.clone(), settled)) {
                    continue;
                }
                // Routes a click on a kept row to its server, as a read would have.
                items.iter().for_each(|i| wire.note_session(&i.session_id, &id));
                self.index.insert((id.clone(), settled), items);
            }
        }
    }

    /// A server answered with one side of its sessions.
    pub fn sessions_landed(&mut self, server: &str, settled: bool, items: &[SessionIndexItem]) {
        self.index.insert((server.into(), settled), items.to_vec());
        self.listed.insert(server.into());
    }

    pub fn projects_landed(&mut self, server: &str, projects: &[Project]) {
        self.projects.insert(server.into(), projects.to_vec());
        self.projected.insert(server.into());
    }

    pub fn bots_landed(&mut self, server: &str, bots: &[Bot]) {
        self.bots.insert(server.into(), bots.to_vec());
    }

    pub fn preview_landed(&mut self, server: &str, session: &str, preview: BotPreview) {
        let held = self.previews.entry(server.into()).or_default();
        held.insert(session.into(), preview);
    }

    pub fn sessions(&self, server: &str, settled: bool) -> Option<&Vec<SessionIndexItem>> {
        self.index.get(&(server.into(), settled))
    }

    pub fn projects(&self, server: &str) -> Option<&Vec<Project>> {
        self.projects.get(server)
    }

    pub fn bots(&self, server: &str) -> Option<&Vec<Bot>> {
        self.bots.get(server)
    }

    pub fn previews(&self, server: &str) -> Option<&BTreeMap<String, BotPreview>> {
        self.previews.get(server)
    }

    /// Copies each remote's share of the live lists, so a session started or
    /// retitled since its last read is kept too. Before a server's rows leave
    /// the screen, since after there are none to copy: a server turned off is
    /// skipped for that same reason.
    pub fn take_share(&mut self, servers: &Servers, live: &[SessionIndexItem], projects: &[Project]) {
        for id in servers.list.iter().filter(|s| s.on).map(|s| &s.id) {
            if self.listed.contains(id) {
                let mine = live.iter().filter(|i| server_of(&i.cwd) == id);
                self.index.insert((id.clone(), false), mine.map(index_row).collect());
            }
            if self.projected.contains(id) {
                let mine = projects.iter().filter(|p| server_of(&p.path) == id);
                self.projects.insert(id.clone(), mine.cloned().collect());
            }
        }
    }

    /// Makes each remote's file ready for [`write_all`].
    pub fn gather(&mut self, servers: &Servers, pr_of: PrOf, status_of: &dyn Fn(&SessionIndexItem) -> SessionStatus) {
        for id in servers.list.iter().map(|s| &s.id) {
            if !self.listed.contains(id) && !self.projected.contains(id) {
                continue;
            }
            let sessions = self.index.get(&(id.clone(), false)).map(|rows| {
                let keep = |row| kept_row(row, pr_of(row), status_of(row), self.before.get(&row.session_id));
                rows.iter().map(keep).collect::<Vec<_>>()
            });
            for row in sessions.iter().flatten() {
                self.before.insert(row.session_id.clone(), row.clone());
            }
            let cache = ServerCache {
                sessions,
                archived: self.index.get(&(id.clone(), true)).cloned(),
                projects: self.projects.get(id).cloned(),
                bots: self.bots.get(id).cloned(),
                previews: self.previews.get(id).cloned(),
                gh_login: self.logins.get(id).cloned(),
            };
            self.writes.entry(id.clone()).or_default().next = Some(cache);
        }
    }
}

/// `prev` without the rows of servers no longer shown, plus the kept rows of
/// each unreachable server that draws none: after a restart, or one turned back
/// on while still down. A server already drawing rows keeps them, since those
/// are newer than anything kept. `None` where nothing moves.
pub fn with_kept<'k, T: Clone + 'k>(
    prev: &[T],
    servers: &Servers,
    kept: impl Fn(&str) -> Option<&'k Vec<T>>,
    path_of: impl Fn(&T) -> &str,
) -> Option<Vec<T>> {
    let shown = |item: &&T| servers.shown(server_of(path_of(item)));
    let mut next: Vec<T> = prev.iter().filter(shown).cloned().collect();
    let mut moved = next.len() != prev.len();
    for server in servers.unreachable() {
        let Some(rows) = kept(&server).filter(|r| !r.is_empty()) else {
            continue;
        };
        if next.iter().all(|i| server_of(path_of(i)) != server) {
            // Where the server list puts it, whichever went down first.
            let rank =
                |id: &str| (id != LOCAL).then(|| servers.list.iter().position(|s| s.id == id).unwrap_or(usize::MAX));
            let own = rank(&server);
            let later = next.iter().position(|i| rank(server_of(path_of(i))) > own);
            let at = later.unwrap_or(next.len());
            next.splice(at..at, rows.iter().cloned());
            moved = true;
        }
    }
    moved.then_some(next)
}

/// A row as the index holds it. A session created this run can enter the list as
/// its whole snapshot, and a cache of every server's rows has no use for a
/// transcript.
fn index_row(item: &SessionIndexItem) -> SessionIndexItem {
    let mut item = item.clone();
    item.unknown.remove("events");
    item
}

/// The GitHub repo a kept row's PR was last seen in: what reads and merges that
/// PR through This Mac while its machine is down.
pub fn kept_repo(item: &SessionIndexItem) -> Option<&str> {
    item.unknown.get("prRepo")?.as_str()
}

/// `row` as kept. `prOpen` marks one whose PR was last seen open, which is what
/// lets a removal warn about it once the machine can no longer be asked
/// (`machines::unfinished`), and `status` is the live one where the app heard a
/// newer one than the row's. A PR not read yet this run leaves what was kept
/// `before` as it was. `prRepo` names the PR's repo, and a PR merged or gone
/// leaves it standing.
fn kept_row(
    row: &SessionIndexItem,
    pr: Option<Option<SeenPr>>,
    status: SessionStatus,
    before: Option<&SessionIndexItem>,
) -> SessionIndexItem {
    let mut next = row.clone();
    next.status = status;
    let was_open = [Some(row), before]
        .into_iter()
        .flatten()
        .any(|i| i.unknown.get("prOpen") == Some(&Value::Bool(true)));
    let open = match &pr {
        Some(pr) => pr.as_ref().is_some_and(|p| p.open),
        None => was_open,
    };
    let repo = pr.flatten().and_then(|p| p.repo);
    let repo = repo
        .or_else(|| kept_repo(row).map(str::to_string))
        .or_else(|| before.and_then(kept_repo).map(str::to_string));
    if open {
        next.unknown.insert("prOpen".into(), true.into());
    } else {
        next.unknown.remove("prOpen");
    }
    if let Some(repo) = repo {
        next.unknown.insert("prRepo".into(), repo.into());
    }
    next
}

/// Reads what is on disk, then runs `then`.
pub fn load<H: Host>(app: &mut H, then: impl FnOnce(&mut H) + Send + 'static) {
    app.call_on(Some(LOCAL), "server_caches", json!({}), |app, reply| {
        let wire = app.wire().clone();
        app.machines().kept.seed(reply.unwrap_or_default(), &wire);
        then(app);
    });
}

/// Files every remote's gathered lists that changed.
pub fn write_all<H: Host>(app: &mut H) {
    let writes = &app.machines().kept.writes;
    let out: Vec<String> = writes
        .iter()
        .filter(|(_, w)| w.next.is_some())
        .map(|(id, _)| id.clone())
        .collect();
    for id in out {
        write(app, &id);
    }
}

/// Sends `server`'s newest cache once no write of it is out, and only where it
/// changed: each replaces the whole file, so two landing out of order would
/// keep the older one.
fn write<H: Host>(app: &mut H, server: &str) {
    let Some(write) = app.machines().kept.writes.get_mut(server).filter(|w| !w.out) else {
        return;
    };
    let Some(cache) = write.next.take().and_then(|c| serde_json::to_value(c).ok()) else {
        return;
    };
    let body = cache.to_string();
    if write.written == body {
        return;
    }
    write.written = body;
    write.out = true;
    let id = server.to_string();
    let args = json!({ "server": server, "cache": cache });
    app.call_on(Some(LOCAL), "save_server_cache", args, move |app, reply| {
        if let Some(write) = app.machines().kept.writes.get_mut(&id) {
            write.out = false;
            if reply.is_err() {
                write.written.clear();
            }
        }
        self::write(app, &id);
    });
}

/// `cache[key]` as a list, without the entries this build can't read.
fn rows<T: DeserializeOwned>(cache: &mut Value, key: &str) -> Option<Vec<T>> {
    let Value::Array(list) = cache.get_mut(key)?.take() else {
        return None;
    };
    Some(readable("a kept row", list))
}

/// `list` without the entries this build can't read: one row from a newer
/// server never costs the rest.
pub fn readable<T: DeserializeOwned>(what: &str, list: Vec<Value>) -> Vec<T> {
    list.into_iter().filter_map(|v| crate::host::read(what, v)).collect()
}

/// What Remove's question adds where tasks there still looked unfinished.
/// Removing is how a stopped machine's tasks leave this device, so the line says
/// what goes and what keeps running.
pub fn unfinished_warning(titles: &[String]) -> Option<String> {
    let count = match titles.len() {
        0 => return None,
        1 => "1 task".to_string(),
        n => format!("{n} tasks"),
    };
    let names: Vec<_> = titles.iter().map(|t| format!("“{t}”")).collect();
    let names = names.join(", ");
    Some(format!(
        "{count} here last looked unfinished — running, waiting on you, or with an unmerged PR: {names}. Removing clears them from this device; anything running keeps running there."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Machines;
    use crate::fixture::server;
    use crate::testing::{Fake, row, up};

    fn save(app: &mut Fake) {
        let Machines { kept, servers, .. } = &mut app.machines;
        kept.gather(servers, &|_| None, &|i| i.status);
        write_all(app);
    }

    const HERE: &str = "/code/dray";
    const BOX: &str = "dray://box/srv/dray";
    const KEPT: &str = "dray://box/srv/web";

    fn kept(prev: &[&'static str], list: Value, rows: Option<Vec<&'static str>>) -> Option<Vec<&'static str>> {
        let list = list.as_array().unwrap().iter().map(|more| server("box", more.clone()));
        let servers = Servers {
            list: list.collect(),
            ..Servers::default()
        };
        with_kept(prev, &servers, |_| rows.as_ref(), |p| p)
    }

    #[test]
    fn hides_a_server_turned_off_and_one_removed() {
        assert_eq!(kept(&[HERE, BOX], json!([{ "on": false }]), None).unwrap(), [HERE]);
        assert_eq!(kept(&[HERE, BOX], json!([]), None).unwrap(), [HERE]);
    }

    #[test]
    fn draws_an_unreachable_servers_kept_rows_where_it_draws_none() {
        let down = json!([{ "status": "disconnected" }]);
        assert_eq!(kept(&[HERE], down.clone(), Some(vec![KEPT])).unwrap(), [HERE, KEPT]);
        // Rows already on screen are newer.
        assert_eq!(kept(&[HERE, BOX], down, Some(vec![KEPT])), None);
    }

    #[test]
    fn a_kept_servers_rows_go_where_the_list_puts_it() {
        let list = ["box", "mac"].map(|id| {
            let status = if id == "box" { "disconnected" } else { "connected" };
            server(id, json!({ "status": status }))
        });
        let servers = Servers {
            list: list.into(),
            ..Servers::default()
        };
        let rows = vec![KEPT];
        let next = with_kept(&[HERE, "dray://mac/x"], &servers, |_| Some(&rows), |p| p);
        assert_eq!(next.unwrap(), [HERE, KEPT, "dray://mac/x"]);
    }

    #[test]
    fn says_when_nothing_moves() {
        assert_eq!(kept(&[HERE, BOX], json!([{}]), None), None);
    }

    fn pr(open: bool, repo: Option<&str>) -> Option<Option<SeenPr>> {
        Some(Some(SeenPr {
            open,
            repo: repo.map(Into::into),
        }))
    }

    /// What a row kept carries beyond its own fields.
    fn marks(row: &SessionIndexItem) -> (bool, Option<&str>) {
        (row.unknown.get("prOpen") == Some(&json!(true)), kept_repo(row))
    }

    #[test]
    fn marks_a_row_whose_pr_is_open_and_only_that() {
        let task = row("t", json!({}));
        let idle = SessionStatus::Idle;
        assert_eq!(marks(&kept_row(&task, pr(true, None), idle, None)), (true, None));
        for seen in [pr(false, None), None, Some(None)] {
            let row = kept_row(&task, seen, idle, None);
            assert_eq!(json!(row), json!(task), "untouched");
        }
    }

    #[test]
    fn clears_a_kept_mark_once_a_newer_read_says_otherwise_and_only_then() {
        let kept = row("t", json!({ "prOpen": true }));
        let idle = SessionStatus::Idle;
        assert_eq!(marks(&kept_row(&kept, pr(false, None), idle, None)), (false, None));
        assert_eq!(marks(&kept_row(&kept, Some(None), idle, None)), (false, None));
        assert_eq!(marks(&kept_row(&kept, None, idle, None)), (true, None));
    }

    #[test]
    fn keeps_the_prs_repo_past_the_pr() {
        let idle = SessionStatus::Idle;
        let open = kept_row(&row("t", json!({})), pr(true, Some("acme/dray")), idle, None);
        assert_eq!(marks(&open), (true, Some("acme/dray")));
        assert_eq!(
            marks(&kept_row(&open, Some(None), idle, None)),
            (false, Some("acme/dray"))
        );
    }

    #[test]
    fn keeps_the_last_kept_fields_on_a_fresh_row_whose_pr_is_not_read_yet() {
        let idle = SessionStatus::Idle;
        let before = row("t", json!({ "prOpen": true, "prRepo": "acme/dray" }));
        let fresh = row("t", json!({}));
        assert_eq!(
            marks(&kept_row(&fresh, None, idle, Some(&before))),
            (true, Some("acme/dray"))
        );
        // A read wins over what was kept, but the repo stays.
        let merged = kept_row(&fresh, pr(false, None), idle, Some(&before));
        assert_eq!(marks(&merged), (false, Some("acme/dray")));
    }

    #[test]
    fn carries_the_live_status_over_the_index_rows() {
        let task = row("t", json!({}));
        let running = kept_row(&task, None, SessionStatus::InProgress, None);
        assert_eq!(running.status, SessionStatus::InProgress);
    }

    #[test]
    fn a_kept_row_carries_no_transcript() {
        let task = row("t", json!({ "events": [{ "id": "1" }], "newer": 1 }));
        assert_eq!(index_row(&task).unknown.keys().collect::<Vec<_>>(), ["newer"]);
    }

    #[test]
    fn counts_and_names_each_unfinished_task() {
        assert_eq!(unfinished_warning(&[]), None);
        let one = unfinished_warning(&["Fix login".into()]).unwrap();
        assert!(one.starts_with("1 task here ") && one.contains("“Fix login”."));
        let two = unfinished_warning(&["A".into(), "B".into()]).unwrap();
        assert!(two.starts_with("2 tasks here ") && two.contains("“A”, “B”."));
    }

    #[test]
    fn seeds_from_disk_under_whatever_was_read_already_and_routes_its_rows() {
        let mut machines = crate::Machines::default();
        let live = [row("new", json!({ "cwd": BOX }))];
        machines.kept.sessions_landed("box", false, &live);
        let old = json!(row("old", json!({ "cwd": BOX })));
        let caches = json!({
            "box": { "sessions": [old, { "nonsense": 1 }], "archived": [old], "ghLogin": null },
            "nas": { "sessions": [json!(row("n", json!({ "cwd": "dray://nas/r" })))] },
        });
        let wire = Wire::fixture(Default::default());
        machines.kept.seed(caches, &wire);
        assert_eq!(machines.kept.sessions("box", false).unwrap()[0].session_id, "new");
        assert_eq!(machines.kept.sessions("box", true).unwrap()[0].session_id, "old");
        assert_eq!(wire.server_of_session("n"), "nas");
        assert_eq!(machines.kept.logins["box"], Value::Null);
    }

    #[test]
    fn files_a_server_only_once_it_answered_and_only_when_it_changed() {
        let mut app = Fake::default();
        up(&mut app, "box", true);
        app.take_sent();
        save(&mut app);
        assert!(app.take_sent().is_empty(), "nothing has been read");

        app.machines
            .kept
            .sessions_landed("box", false, &[row("s", json!({ "cwd": BOX }))]);
        save(&mut app);
        let sent = app.take_sent();
        assert_eq!(
            (sent[0].cmd.as_str(), &sent[0].args["server"]),
            ("save_server_cache", &json!("box"))
        );
        // Qualified, as every other list is held.
        assert_eq!(sent[0].args["cache"]["sessions"][0]["cwd"], BOX);
        save(&mut app);
        assert!(app.take_sent().is_empty(), "nothing moved");

        // One that failed is written again.
        app.machines.kept.sessions_landed("box", false, &[]);
        app.replies.push_back(Err("disk full".into()));
        save(&mut app);
        save(&mut app);
        assert_eq!(app.take_sent().len(), 2);
    }

    #[test]
    fn writes_one_at_a_time_and_the_newest_last() {
        let mut app = Fake::default();
        up(&mut app, "box", true);
        app.take_sent();
        app.slow = true;
        for id in ["a", "b", "c"] {
            app.machines
                .kept
                .sessions_landed("box", false, &[row(id, json!({ "cwd": BOX }))]);
            save(&mut app);
        }
        assert_eq!(app.take_sent().len(), 1);
        app.land_next(Ok(Value::Null));
        let sent = app.take_sent();
        assert_eq!(sent[0].args["cache"]["sessions"][0]["sessionId"], "c");
        app.land_next(Ok(Value::Null));
        assert!(app.take_sent().is_empty());
    }

    #[test]
    fn a_servers_share_is_copied_while_it_is_on_and_once_it_answered() {
        let mut app = Fake::default();
        up(&mut app, "box", true);
        let live = [row("mine", json!({ "cwd": BOX })), row("here", json!({ "cwd": HERE }))];
        let Fake { machines, .. } = &mut app;
        machines.kept.take_share(&machines.servers, &live, &[]);
        assert!(machines.kept.sessions("box", false).is_none());
        machines.kept.sessions_landed("box", false, &[]);
        machines.kept.take_share(&machines.servers, &live, &[]);
        assert_eq!(machines.kept.sessions("box", false).unwrap()[0].session_id, "mine");
        machines.servers.list[0].on = false;
        machines.kept.take_share(&machines.servers, &[], &[]);
        assert_eq!(machines.kept.sessions("box", false).unwrap().len(), 1);
    }
}
