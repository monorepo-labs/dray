//! Settings › Import (#2294): sessions from the reader's other agents, from any
//! connected machine onto any other. Onto follows From until picked.

pub mod scan;
mod tab;

use std::collections::HashMap;
use std::time::Duration;

use scan::{Carry, Found, LOCAL, Pair, Picked, Project, Scans, Step, read_projects, sessions_in};
pub use tab::{draw, header};
use ui_base::{App, Reply, Value, error_text, json};

use crate::later;

/// Another connected machine.
///
/// Nothing fills this in yet: the `machines` job owns the list of servers and
/// the calls to them. See [`ask`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Peer {
    pub id: String,
    pub name: String,
    /// Its `ServerKind` as the wire spells it, once it has said.
    pub kind: Option<String>,
}

type Land = Box<dyn FnOnce(&mut App, Result<Vec<Project>, Value>)>;

#[derive(Default)]
pub struct Import {
    pub peers: Vec<Peer>,
    scans: Scans,
    /// Who waits on each running scan.
    waiters: HashMap<u64, Vec<Land>>,
    page: Page,
    /// Moves on every arrival and departure, so a reply for a page left behind changes nothing.
    visit: u64,
    /// The newest count of every machine, and the newest scan of the pair shown.
    counting: u64,
    round: u64,
}

/// What the page forgets on leaving it.
#[derive(Default)]
struct Page {
    from: Option<String>,
    onto: Option<String>,
    /// Which machine `found` counts against.
    against: Option<String>,
    found: HashMap<String, Found>,
    waiting: usize,
    /// `None` only while a pair's first scan runs.
    projects: Option<Vec<Project>>,
    picked: Picked,
    scanning: bool,
    busy: bool,
    done: bool,
    error: Option<String>,
    missing: Vec<String>,
}

impl Import {
    fn ids(&self) -> Vec<String> {
        let peers = self.peers.iter().map(|p| p.id.clone());
        [LOCAL.to_string()].into_iter().chain(peers).collect()
    }

    fn here(&self, id: &str) -> bool {
        id == LOCAL || self.peers.iter().any(|p| p.id == id)
    }

    /// The machine picked in From. One that went away takes its pick with it.
    fn from(&self) -> String {
        let picked = self.page.from.as_deref().filter(|id| self.here(id));
        picked.unwrap_or(LOCAL).into()
    }

    fn onto(&self) -> String {
        let picked = self.page.onto.clone().filter(|id| self.here(id));
        picked.unwrap_or_else(|| self.from())
    }

    fn pair(&self) -> Pair {
        (self.from(), self.onto())
    }

    fn picked_sessions(&self) -> usize {
        let page = &self.page;
        page.projects.as_ref().map_or(0, |p| sessions_in(p, &page.picked))
    }

    /// Drops the counts of another Onto, which counted against a machine no
    /// longer picked, and shows the kept ones at once.
    fn keep_counts(&mut self, now: i64) {
        let onto = self.onto();
        let same = self.page.against.as_ref() == Some(&onto);
        let was = std::mem::take(&mut self.page.found);
        for id in self.ids() {
            let kept = self.scans.kept(&(id.clone(), onto.clone()), now);
            let found = kept.map(|list| Found::count(&list));
            let found = found.or_else(|| was.get(&id).copied().filter(|_| same));
            self.page.found.extend(found.map(|f| (id, f)));
        }
        self.page.against = Some(onto);
    }

    fn keep_list(&mut self, now: i64) {
        let pair = self.pair();
        let kept = self.scans.kept(&pair, now);
        self.page.picked = kept
            .as_deref()
            .map(|list| self.scans.settle(&pair, list))
            .unwrap_or_default();
        self.page.projects = kept;
        self.page.missing.clear();
        self.page.error = None;
    }
}

/// The page came on screen: kept scans at once, and a fresh one of everything.
pub fn arrive(app: &mut App) {
    leave(app);
    count(app);
    show_pair(app);
}

/// The page left: its picks go, and it is ready to open on what is kept.
pub fn leave(app: &mut App) {
    let now = app.now;
    let my = app.part_mut::<Import>();
    my.visit += 1;
    my.round += 1;
    my.counting += 1;
    my.page = Page::default();
    my.keep_counts(now);
    my.keep_list(now);
}

/// Sends `cmd` to one machine's server.
///
/// Only this machine's own is reachable from here so far, so a call for another
/// goes out as `<id>/<cmd>`, which no server knows. The `machines` job's call by
/// server id takes this function's place.
fn ask(app: &mut App, server: &str, cmd: &str, args: Value, land: impl FnOnce(&mut App, Reply) + Send + 'static) {
    let cmd = match server {
        LOCAL => cmd.to_string(),
        other => format!("{other}/{cmd}"),
    };
    app.call(&cmd, args, |app, reply, _| land(app, reply));
}

/// Scans the pair's From for what importing onto its Onto would bring, and
/// keeps the answer. One already running is waited on instead.
fn scan_pair(app: &mut App, pair: Pair, land: impl FnOnce(&mut App, Result<Vec<Project>, Value>) + 'static) {
    let my = app.part_mut::<Import>();
    let scan = match my.scans.begin(&pair) {
        Ok(scan) => scan,
        Err(id) => return my.waiters.entry(id).or_default().push(Box::new(land)),
    };
    my.waiters.insert(scan.id, vec![Box::new(land)]);
    let ended = move |app: &mut App, reply: Reply| {
        let now = app.now;
        let found = reply.map(read_projects);
        let my = app.part_mut::<Import>();
        my.scans.end(&scan, found.as_deref().ok(), now);
        for land in my.waiters.remove(&scan.id).unwrap_or_default() {
            land(app, found.clone());
        }
    };
    let (from, onto) = pair;
    if from == onto {
        return ask(app, &from, "import_scan", json!({}), ended);
    }
    ask(app, &onto, "import_known", json!({}), move |app, known| match known {
        Ok(known) => ask(app, &from, "import_scan", json!({ "onto": known }), ended),
        Err(e) => ended(app, Err(e)),
    });
}

/// Counts what every machine holds to import onto the picked one, so a row
/// agrees with the projects listed under it.
fn count(app: &mut App) {
    let now = app.now;
    let my = app.part_mut::<Import>();
    my.keep_counts(now);
    my.counting += 1;
    let (mine, onto, ids) = (my.counting, my.onto(), my.ids());
    my.page.waiting = ids.len();
    for id in ids {
        scan_pair(app, (id.clone(), onto.clone()), move |app, found| {
            let my = app.part_mut::<Import>();
            if my.counting != mine {
                return;
            }
            let found = found.map_or_else(|e| Found::failed(&e), |list| Found::count(&list));
            my.page.found.insert(id, found);
            my.page.waiting -= 1;
        });
    }
}

/// Lists the picked pair's projects, a kept scan first.
fn show_pair(app: &mut App) {
    let now = app.now;
    app.part_mut::<Import>().keep_list(now);
    scan(app, |_| {});
}

/// Scans the pair shown again, then does `then`. What the reader unpicked stays so.
fn scan(app: &mut App, then: impl FnOnce(&mut App) + 'static) {
    let my = app.part_mut::<Import>();
    my.round += 1;
    my.page.scanning = true;
    let (mine, pair) = (my.round, my.pair());
    scan_pair(app, pair.clone(), move |app, found| {
        let my = app.part_mut::<Import>();
        if my.round == mine {
            my.page.scanning = false;
            match found {
                Ok(found) => {
                    my.page.picked = my.scans.settle(&pair, &found);
                    my.page.projects = Some(found);
                }
                // A failed refresh leaves a kept list standing.
                Err(_) => drop(my.page.projects.get_or_insert_default()),
            }
        }
        then(app);
    });
}

/// Changes a machine pick, and rereads what hangs off it.
fn repoint(app: &mut App, change: impl FnOnce(&mut Page)) {
    let my = app.part_mut::<Import>();
    let was = my.pair();
    change(&mut my.page);
    let is = my.pair();
    if was.1 != is.1 {
        count(app);
    }
    if was != is {
        show_pair(app);
    }
}

/// Picks the machine to import from.
pub fn pick_from(app: &mut App, id: &str) {
    repoint(app, |page| page.from = Some(id.into()));
}

/// Picks the machine to import onto.
pub fn pick_onto(app: &mut App, id: &str) {
    repoint(app, |page| page.onto = Some(id.into()));
}

/// Picks a project, or lets it go.
pub fn toggle(app: &mut App, path: &str) {
    let my = app.part_mut::<Import>();
    let mut picked = my.page.picked.clone();
    if !picked.remove(path) {
        picked.insert(path.into());
    }
    let pair = my.pair();
    my.scans
        .pick(&pair, my.page.projects.as_deref().unwrap_or_default(), picked.clone());
    my.page.picked = picked;
}

/// Imports the picked projects' sessions, then scans again so what came in is
/// no longer offered. The server scans afresh to import, so a session gone since
/// the list was drawn is skipped and the rest still come in.
pub fn run(app: &mut App) {
    let my = app.part_mut::<Import>();
    let page = &mut my.page;
    let Some(projects) = page.projects.as_ref().filter(|_| !page.busy) else {
        return;
    };
    let picked = projects.iter().filter(|p| page.picked.contains(&p.path));
    let paths: Vec<_> = picked.map(|p| p.path.clone()).collect();
    if paths.is_empty() {
        return;
    }
    page.busy = true;
    page.error = None;
    page.missing.clear();
    let (visit, (from, onto)) = (my.visit, my.pair());
    if from == onto {
        let args = json!({ "projects": paths });
        return ask(app, &from, "import_sessions", args, move |app, reply| {
            landed(app, visit, reply)
        });
    }
    carry(app, visit, Carry::new(&from, &onto, paths), Value::Null);
}

fn carry(app: &mut App, visit: u64, mut trip: Carry, answer: Value) {
    match trip.next(answer) {
        Step::Done(result) => landed(app, visit, Ok(result)),
        Step::Ask(server, cmd, args) => ask(app, &server, cmd, args, move |app, reply| match reply {
            Ok(answer) => carry(app, visit, trip, answer),
            Err(e) => landed(app, visit, Err(e)),
        }),
    }
}

fn landed(app: &mut App, visit: u64, reply: Reply) {
    let my = app.part_mut::<Import>();
    if reply.is_ok() {
        my.scans.forget();
    }
    if my.visit != visit {
        return;
    }
    let result = match reply {
        Ok(result) => result,
        Err(e) => {
            my.page.error = Some(error_text(&e));
            my.page.busy = false;
            return;
        }
    };
    let missing = result["missing"].as_array().into_iter().flatten();
    my.page.missing = missing.filter_map(Value::as_str).map(String::from).collect();
    scan(app, move |app| {
        let page = &mut app.part_mut::<Import>().page;
        page.busy = false;
        if !std::mem::replace(&mut page.done, true) {
            later(app, Duration::from_secs(2), |app| {
                app.part_mut::<Import>().page.done = false
            });
        }
        count(app);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(paths: &[&str]) -> Value {
        let project = |p: &&str| json!({ "path": p, "name": p, "attached": true, "agents": [{ "harness": "codex", "count": 2 }] });
        json!(paths.iter().map(project).collect::<Vec<_>>())
    }

    fn app(answers: &[(&str, Value)]) -> App {
        let mut app = App::bare();
        app.answers(answers);
        app.part_mut::<Import>().peers = vec![Peer {
            id: "vps".into(),
            name: "vps".into(),
            kind: None,
        }];
        app
    }

    fn page(app: &App) -> &Page {
        &app.part::<Import>().unwrap().page
    }

    #[test]
    fn onto_follows_from_until_picked() {
        let mut app = app(&[]);
        arrive(&mut app);
        pick_from(&mut app, "vps");
        assert_eq!(app.part::<Import>().unwrap().pair(), ("vps".into(), "vps".into()));
        pick_onto(&mut app, LOCAL);
        assert_eq!(app.part::<Import>().unwrap().pair(), ("vps".into(), LOCAL.into()));
        app.part_mut::<Import>().peers.clear();
        assert_eq!(app.part::<Import>().unwrap().pair(), (LOCAL.into(), LOCAL.into()));
    }

    #[test]
    fn everything_found_comes_picked_and_an_unpick_lasts() {
        let mut app = app(&[("import_scan", list(&["/a", "/b"]))]);
        arrive(&mut app);
        assert_eq!(app.part::<Import>().unwrap().picked_sessions(), 4);
        toggle(&mut app, "/a");
        leave(&mut app);
        assert_eq!(app.part::<Import>().unwrap().picked_sessions(), 2);
        arrive(&mut app);
        assert_eq!(app.part::<Import>().unwrap().picked_sessions(), 2);
    }

    #[test]
    fn an_import_says_what_was_missing_and_scans_again() {
        let done = json!({ "imported": 2, "projects": [], "missing": ["ghost"] });
        let mut app = app(&[("import_scan", list(&["/a"])), ("import_sessions", done)]);
        arrive(&mut app);
        run(&mut app);
        let page = page(&app);
        assert_eq!((page.busy, page.done, page.waiting), (false, true, 0));
        assert_eq!(page.missing, ["ghost"]);
        assert_eq!(page.error, None);
    }

    #[test]
    fn a_failed_import_says_why_and_keeps_the_list() {
        let mut app = app(&[("import_scan", list(&["/a"]))]);
        arrive(&mut app);
        run(&mut app);
        assert!(page(&app).error.as_deref().unwrap().contains("import_sessions"));
        assert!(!page(&app).busy && !page(&app).done);
        assert_eq!(page(&app).projects.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn a_failed_scan_lists_nothing_and_a_failed_refresh_keeps_the_list() {
        let mut app = app(&[]);
        arrive(&mut app);
        assert_eq!(page(&app).projects, Some(Vec::new()));
        app.answers(&[("import_scan", list(&["/a"]))]);
        arrive(&mut app);
        app.answers(&[]);
        arrive(&mut app);
        assert_eq!(page(&app).projects.as_ref().unwrap().len(), 1);
    }
}
