//! Settings › Import (#2294): sessions from the reader's other agents, from any
//! connected machine onto any other. Onto follows From until picked.

pub mod scan;
mod tab;

use std::collections::HashMap;
use std::time::Duration;

use scan::{Carry, Found, Pair, Picked, Project, Scans, Step, read_projects, sessions_in};
pub use tab::draw;
use ui_base::cloud::{Cloud, LOCAL, Server, ServerStatus};
use ui_base::{App, Reply, Value, error_text, json};

use crate::later;

type Land = Box<dyn FnOnce(&mut App, Result<Vec<Project>, Value>)>;

#[derive(Default)]
pub struct Import {
    scans: Scans,
    /// Who waits on each running scan.
    waiters: HashMap<u64, Vec<Land>>,
    page: Page,
    /// Moves on every arrival and departure, so a reply for a page left behind changes nothing.
    visit: u64,
    /// The newest count of every machine, and the newest scan of the pair shown.
    counting: u64,
    round: u64,
    /// The machines last counted, and the pair last listed.
    counted: Vec<String>,
    listed: Option<Pair>,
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

/// The other machines sessions can come from or go to: every connected one but
/// a task's own.
fn others(cloud: &Cloud) -> Vec<Server> {
    let mut servers = cloud.servers();
    servers.retain(|s| s.status == ServerStatus::Connected && !(s.cloud && !s.cloud_bot));
    servers
}

fn ids(cloud: &Cloud) -> Vec<String> {
    let others = others(cloud).into_iter().map(|s| s.id);
    [LOCAL.to_string()].into_iter().chain(others).collect()
}

impl Import {
    /// From and Onto as they stand among the machines `ids`. One that went away
    /// takes its pick with it.
    fn pair(&self, ids: &[String]) -> Pair {
        let here = |id: &Option<String>| id.clone().filter(|id| ids.contains(id));
        let from = here(&self.page.from).unwrap_or_else(|| LOCAL.into());
        let onto = here(&self.page.onto).unwrap_or_else(|| from.clone());
        (from, onto)
    }

    fn picked_sessions(&self) -> usize {
        let page = &self.page;
        page.projects.as_ref().map_or(0, |p| sessions_in(p, &page.picked))
    }

    /// Drops the counts of another Onto, which counted against a machine no
    /// longer picked, and shows the kept ones at once.
    fn keep_counts(&mut self, ids: &[String], now: i64) {
        let onto = self.pair(ids).1;
        let same = self.page.against.as_ref() == Some(&onto);
        let was = std::mem::take(&mut self.page.found);
        for id in ids {
            let kept = self.scans.kept(&(id.clone(), onto.clone()), now);
            let found = kept.map(|list| Found::count(&list));
            let found = found.or_else(|| was.get(id).copied().filter(|_| same));
            self.page.found.extend(found.map(|f| (id.clone(), f)));
        }
        self.page.against = Some(onto);
    }

    fn keep_list(&mut self, ids: &[String], now: i64) {
        let pair = self.pair(ids);
        let kept = self.scans.kept(&pair, now);
        self.page.picked = kept
            .as_deref()
            .map(|list| self.scans.settle(&pair, list))
            .unwrap_or_default();
        self.page.projects = kept;
        self.page.missing.clear();
        self.page.error = None;
        self.listed = Some(pair);
    }
}

/// The page came on screen: kept scans at once, and a fresh one of everything.
pub fn arrive(app: &mut App) {
    leave(app);
    count(app);
    show_pair(app);
}

/// The list of machines moved under the page: counts them all again, and lists
/// the pair again where one it was between has gone.
fn machines_moved(app: &mut App) {
    let ids = ids(&app.cloud);
    let my = app.part_mut::<Import>();
    let (counted, listed) = (my.counted == ids, my.listed == Some(my.pair(&ids)));
    if !counted {
        count(app);
    }
    if !listed {
        show_pair(app);
    }
}

/// The page left: its picks go, and it is ready to open on what is kept.
pub fn leave(app: &mut App) {
    let (now, ids) = (app.now, ids(&app.cloud));
    let my = app.part_mut::<Import>();
    my.visit += 1;
    my.round += 1;
    my.counting += 1;
    my.page = Page::default();
    my.keep_counts(&ids, now);
    my.keep_list(&ids, now);
}

/// Sends `cmd` to one machine's server.
fn ask(app: &mut App, server: &str, cmd: &str, args: Value, land: impl FnOnce(&mut App, Reply) + Send + 'static) {
    if server == LOCAL {
        return app.call(cmd, args, |app, reply, _| land(app, reply));
    }
    let sent = app.cloud.invoke::<Value>(server, cmd, args);
    app.wait(sent, |app, reply, _| land(app, reply.map_err(|e| json!(e.text))));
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
    let answered = move |app: &mut App, reply: Reply| {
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
        return ask(app, &from, "import_scan", json!({}), answered);
    }
    ask(app, &onto, "import_known", json!({}), move |app, known| match known {
        Ok(known) => ask(app, &from, "import_scan", json!({ "onto": known }), answered),
        Err(e) => answered(app, Err(e)),
    });
}

/// Counts what every machine holds to import onto the picked one, so a row
/// agrees with the projects listed under it.
fn count(app: &mut App) {
    let (now, ids) = (app.now, ids(&app.cloud));
    let my = app.part_mut::<Import>();
    my.keep_counts(&ids, now);
    my.counted = ids.clone();
    my.counting += 1;
    let (mine, onto) = (my.counting, my.pair(&ids).1);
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
    let (now, ids) = (app.now, ids(&app.cloud));
    app.part_mut::<Import>().keep_list(&ids, now);
    scan(app, |_| {});
}

/// Scans the pair shown again, then does `then`. What the reader unpicked stays so.
fn scan(app: &mut App, then: impl FnOnce(&mut App) + 'static) {
    let ids = ids(&app.cloud);
    let my = app.part_mut::<Import>();
    my.round += 1;
    my.page.scanning = true;
    let (mine, pair) = (my.round, my.pair(&ids));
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
    let ids = ids(&app.cloud);
    let my = app.part_mut::<Import>();
    let was = my.pair(&ids);
    change(&mut my.page);
    let is = my.pair(&ids);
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
    let ids = ids(&app.cloud);
    let my = app.part_mut::<Import>();
    let mut picked = my.page.picked.clone();
    if !picked.remove(path) {
        picked.insert(path.into());
    }
    let pair = my.pair(&ids);
    my.scans
        .pick(&pair, my.page.projects.as_deref().unwrap_or_default(), picked.clone());
    my.page.picked = picked;
}

/// Imports the picked projects' sessions, then scans again so what came in is
/// no longer offered. The server scans afresh to import, so a session gone since
/// the list was drawn is skipped and the rest still come in.
pub fn run(app: &mut App) {
    let ids = ids(&app.cloud);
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
    let (visit, (from, onto)) = (my.visit, my.pair(&ids));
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
    scan(app, move |app| ended(app, visit));
}

/// The scan after an import is in: the button ticks for a moment, unless the
/// page has left since, and the one there now imported nothing.
fn ended(app: &mut App, visit: u64) {
    let my = app.part_mut::<Import>();
    if my.visit != visit {
        return;
    }
    my.page.busy = false;
    if !std::mem::replace(&mut my.page.done, true) {
        later(app, Duration::from_secs(2), |app| {
            app.part_mut::<Import>().page.done = false
        });
    }
    count(app);
}

#[cfg(test)]
mod tests {
    use std::pin::Pin;
    use std::sync::Arc;

    use rune::{Cx, El, Env, Runtime};
    use ui_base::Part;
    use ui_base::cloud::Host;

    use super::*;

    fn list(paths: &[&str]) -> Value {
        let project = |p: &&str| json!({ "path": p, "name": p, "attached": true, "agents": [{ "harness": "codex", "count": 2 }] });
        json!(paths.iter().map(project).collect::<Vec<_>>())
    }

    /// Other machines that each hold one project of two sessions.
    struct Others;

    impl Host for Others {
        fn call(&self, _: &str, cmd: &str, _: Value, done: Box<dyn FnOnce(Reply) + Send>) {
            done(match cmd {
                "import_scan" => Ok(list(&["/there"])),
                "import_known" => Ok(json!({})),
                _ => Err(json!(format!("unknown command {cmd}"))),
            });
        }

        fn changed(&self) {}

        fn save(&self, _: &str, _: Value) {}

        fn open_url(&self, _: &str) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send>> {
            Box::pin(std::future::ready(Ok(())))
        }
    }

    fn server(id: &str, status: ServerStatus) -> Server {
        Server {
            id: id.into(),
            name: id.into(),
            status,
            ..Server::default()
        }
    }

    fn app(answers: &[(&str, Value)]) -> App {
        let mut app = App::bare();
        app.answers(answers);
        app.cloud.set_host(Arc::new(Others));
        app.cloud.set_servers(vec![server("vps", ServerStatus::Connected)]);
        app
    }

    fn page(app: &App) -> &Page {
        &app.part::<Import>().unwrap().page
    }

    fn pair(app: &App) -> (String, String) {
        app.part::<Import>().unwrap().pair(&ids(&app.cloud))
    }

    #[test]
    fn onto_follows_from_until_picked() {
        let mut app = app(&[]);
        arrive(&mut app);
        pick_from(&mut app, "vps");
        assert_eq!(pair(&app), ("vps".into(), "vps".into()));
        pick_onto(&mut app, LOCAL);
        assert_eq!(pair(&app), ("vps".into(), LOCAL.into()));
        app.cloud.set_servers(Vec::new());
        assert_eq!(pair(&app), (LOCAL.into(), LOCAL.into()));
    }

    #[test]
    fn lists_connected_machines_and_never_a_tasks_own() {
        let app = app(&[]);
        let made = |id, cloud_bot| Server {
            cloud: true,
            cloud_bot,
            ..server(id, ServerStatus::Connected)
        };
        app.cloud.set_servers(vec![
            server("vps", ServerStatus::Connected),
            server("off", ServerStatus::Disconnected),
            server("waking", ServerStatus::Connecting),
            made("task", false),
            made("bot", true),
        ]);
        assert_eq!(ids(&app.cloud), [LOCAL, "vps", "bot"]);
    }

    fn view(app: &App, _: &mut Cx<App>) -> El {
        let tab = crate::SettingsExtras.draw(ui_base::Place::SettingsTab("import"), app);
        rune::el().w_full().h_full().children(tab)
    }

    #[test]
    fn counts_again_as_a_machine_comes_and_lists_again_as_one_goes() {
        let app = app(&[("import_scan", list(&["/a", "/b"])), ("import_known", json!({}))]);
        app.cloud.set_servers(Vec::new());
        let mut rt = Runtime::new(app, view, (800.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|app, _| {
            assert_eq!(page(app).found.len(), 1);
            app.cloud.set_servers(vec![server("vps", ServerStatus::Connected)]);
        });
        rt.frame(0.1);
        rt.update(|app, _| {
            let there = Found::Counted {
                projects: 1,
                sessions: 2,
            };
            assert_eq!(page(app).found.get("vps"), Some(&there));
            pick_from(app, "vps");
            assert_eq!(page(app).projects.as_ref().unwrap().len(), 1);
            app.cloud.set_servers(Vec::new());
        });
        rt.frame(0.1);
        rt.update(|app, _| {
            assert_eq!(page(app).projects.as_ref().unwrap().len(), 2);
            assert_eq!(page(app).found.len(), 1);
        });
    }

    #[test]
    fn hands_its_button_up_to_the_heading() {
        let mut app = app(&[("import_scan", list(&["/a"]))]);
        arrive(&mut app);
        let (_, heading) = ui_settings_rows::with_heading(|| draw(&app));
        assert_eq!(heading.actions.len(), 1);
    }

    #[test]
    fn an_import_ending_late_marks_nothing_on_a_page_opened_since() {
        let mut app = app(&[("import_scan", list(&["/a"]))]);
        arrive(&mut app);
        let visit = app.part::<Import>().unwrap().visit;
        leave(&mut app);
        arrive(&mut app);
        ended(&mut app, visit);
        assert!(!page(&app).done);
        let visit = app.part::<Import>().unwrap().visit;
        ended(&mut app, visit);
        assert!(page(&app).done);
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
