//! The attach dialog's state and what moves it. `attach_view` draws it.

use std::collections::HashSet;
use std::rc::Rc;

use rune::{FileDialogOptions, TextEdit, Tx};
use ui_base::dray_core::projects::GithubRepo;
use ui_base::{Action, App, Reply, Value, error_text, json};

use crate::gh;
use crate::servers::{self, Server};

/// The last list each server answered, drawn at once while a fresh one is read
/// behind it. A stale mark lasts only until that read lands.
const REPOS: &str = "ade.githubRepos";

/// The server button, and its menu's name in [`App::menu`].
pub const SERVERS: &str = "attach-project/server";
pub const PATH_FIELD: &str = "attach/path/text";

/// Why there is no list to draw.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// `gh` is missing or logged out, which has a cure to show.
    Gh(gh::Missing),
    /// Anything else, in its own words.
    Said(String),
}

#[derive(Default)]
pub struct Attach {
    pub open: bool,
    pub server: Server,
    pub repos: Option<Vec<Rc<GithubRepo>>>,
    pub refused: Option<Refused>,
    pub loading: bool,
    pub query: TextEdit,
    pub path: TextEdit,
    /// The path field is up. It is behind a button: most attaches are a repo or
    /// the folder dialog.
    pub typing: bool,
    /// A row picks; Attach acts.
    pub picked: Option<String>,
    pub cloning: Option<String>,
    pub progress: String,
    pub failure: Option<String>,
    pub gh: gh::Cure,
    /// Only the newest read may land, or an older one finishing late puts back
    /// what the newer one replaced.
    pub reads: u64,
}

pub fn state(app: &App) -> Option<&Attach> {
    app.part::<Attach>().filter(|a| a.open)
}

pub fn edit(app: &mut App) -> &mut Attach {
    app.part_mut::<Attach>()
}

/// Opens on `initial`, the server the picker is showing. State resets here and
/// not on close, so a clone the reader closed the dialog on still lands, and
/// reopens on the server it is running on.
pub fn open(app: &mut App, initial: Server) {
    let server = initial.filter(|id| servers::remotes(app).any(|r| r.id == *id));
    let a = edit(app);
    if a.cloning.is_none() {
        a.server = server;
    }
    a.open = true;
    a.query = TextEdit::new("");
    // The dialog focuses it, which Rune writes here only at the first edit.
    a.query.focused = true;
    a.path = TextEdit::new("");
    a.typing = false;
    a.failure = None;
    a.picked = None;
    read(app);
}

pub fn close(app: &mut App) {
    // Its server menu goes with it, or the next open would find it down.
    if app.menu(SERVERS).is_some() {
        app.menu = None;
    }
    edit(app).open = false;
}

pub fn set_server(app: &mut App, server: Server) {
    let a = edit(app);
    if a.server == server {
        return;
    }
    a.server = server;
    a.picked = None;
    read(app);
}

/// Reads the server's repositories, over the list it gave last time.
pub fn read(app: &mut App) {
    let server = edit(app).server.clone();
    let kept = kept(app, &server);
    let a = edit(app);
    a.reads += 1;
    a.repos = kept;
    a.refused = None;
    a.loading = true;
    a.gh.reset();
    let n = a.reads;
    let asked = server.clone();
    servers::ask(app, &server, "github_repos", json!({}), move |app, reply, _| {
        landed(app, n, &asked, reply);
    });
}

fn landed(app: &mut App, n: u64, server: &Server, reply: Reply) {
    if edit(app).reads != n {
        return;
    }
    edit(app).loading = false;
    match reply {
        Ok(list) => {
            keep(app, server, &list);
            edit(app).repos = Some(parse(&list));
        }
        Err(e) => edit(app).refused = Some(refusal(&e)),
    }
}

fn parse(list: &Value) -> Vec<Rc<GithubRepo>> {
    let rows = list.as_array().into_iter().flatten();
    rows.filter_map(|r| serde_json::from_value(r.clone()).ok())
        .map(Rc::new)
        .collect()
}

/// This machine files under React's own name for it.
fn filed(server: &Server) -> &str {
    server.as_deref().unwrap_or("local")
}

fn kept(app: &App, server: &Server) -> Option<Vec<Rc<GithubRepo>>> {
    app.prefs.get(REPOS)?.get(filed(server)).map(parse)
}

fn keep(app: &mut App, server: &Server, list: &Value) {
    let mut all = match app.prefs.get(REPOS) {
        Some(Value::Object(all)) => all.clone(),
        _ => Default::default(),
    };
    all.insert(filed(server).into(), list.clone());
    app.prefs.set(REPOS, Value::Object(all));
}

/// A typed reason from `gh`, or the transport's own sentence.
fn refusal(e: &Value) -> Refused {
    match e["kind"].as_str() {
        Some("no_cli") => Refused::Gh(gh::Missing::NoCli),
        Some("not_authenticated") => Refused::Gh(gh::Missing::LoggedOut),
        Some("other") => Refused::Said(e["detail"].as_str().unwrap_or_default().into()),
        Some(_) => Refused::Said("Could not read repositories.".into()),
        None => Refused::Said(error_text(e)),
    }
}

pub fn progress(app: &mut App, payload: &Value) {
    let from = app.machines.from().to_string();
    let a = edit(app);
    if from == servers::id(&a.server) && a.cloning.is_some() && payload["slug"].as_str() == a.cloning.as_deref() {
        // git pads its columns with spaces, which a page draws as one.
        let words = payload["line"].as_str().unwrap_or_default().split_whitespace();
        a.progress = words.collect::<Vec<_>>().join(" ");
    }
}

impl Attach {
    /// The rows the search leaves.
    pub fn shown(&self) -> Vec<Rc<GithubRepo>> {
        let needle = self.query.text.trim().to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&needle);
        let repos = self.repos.iter().flatten();
        repos
            .filter(|r| needle.is_empty() || has(&r.slug) || r.description.as_deref().is_some_and(has))
            .cloned()
            .collect()
    }

    /// The row Attach would act on. One the search has since hidden is not one
    /// the reader can see they are attaching.
    pub fn repo(&self) -> Option<Rc<GithubRepo>> {
        let picked = self.picked.as_deref()?;
        self.shown().into_iter().find(|r| r.slug == picked)
    }

    pub fn ready(&self) -> bool {
        if self.typing {
            !self.path.text.trim().is_empty()
        } else {
            self.repo().is_some()
        }
    }
}

/// The paths already projects here.
pub fn attached(app: &App) -> HashSet<String> {
    app.store.projects.iter().map(|p| p.path.clone()).collect()
}

pub fn pick(app: &mut App, slug: &str) {
    let a = edit(app);
    a.picked = Some(slug.into());
    a.typing = false;
}

pub fn toggle_typing(app: &mut App, tx: &mut Tx) {
    let a = edit(app);
    a.typing = !a.typing;
    if a.typing {
        tx.focus_when_shown(PATH_FIELD, false);
    }
}

/// Attach, or Return in the path field.
pub fn submit(app: &mut App) {
    let a = edit(app);
    if a.cloning.is_some() || !a.ready() {
        return;
    }
    if a.typing {
        let (server, path) = (a.server.clone(), a.path.text.trim().to_string());
        return add(app, server, path);
    }
    let Some(repo) = a.repo() else { return };
    if let Some(path) = &repo.path {
        let server = a.server.clone();
        return add(app, server, path.clone());
    }
    a.cloning = Some(repo.slug.clone());
    a.progress.clear();
    a.failure = None;
    let server = a.server.clone();
    servers::ask(app, &server, "clone_github_repo", json!({ "slug": repo.slug }), {
        let server = server.clone();
        move |app, reply, tx| cloned(app, &server, reply, tx)
    });
}

fn cloned(app: &mut App, server: &Server, reply: Reply, tx: &mut Tx) {
    edit(app).cloning = None;
    land(app, server, reply, tx);
}

fn add(app: &mut App, server: Server, path: String) {
    edit(app).failure = None;
    servers::ask(app, &server, "add_project", json!({ "path": path }), {
        let server = server.clone();
        move |app, reply, tx| land(app, &server, reply, tx)
    });
}

/// The OS's own folder dialog, which sees this machine alone.
pub fn choose_folder(tx: &mut Tx) {
    tx.open_folder(FileDialogOptions::default(), |app: &mut App, answer, _| {
        // React says nothing of a dialog that failed to open either.
        if let Ok(Some(folder)) = answer {
            add(app, None, folder.to_string_lossy().into_owned());
        }
    });
}

/// Every way in ends in the server's whole list, the project just attached
/// stamped newest. Attaching a known one selects it.
fn land(app: &mut App, server: &Server, reply: Reply, tx: &mut Tx) {
    match reply {
        Ok(list) => {
            let server = servers::id(server);
            app.chats(|store| store.attached(server, list));
            if let Some(path) = app.store.project.clone() {
                app.act(Action::PickProject(Some(path)), tx);
            }
            close(app);
        }
        Err(e) => edit(app).failure = Some(error_text(&e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Heard, app as bare};
    use ui_base::fixture;
    use ui_base::servers::fixture::server;

    const DRAY: &str = fixture::DRAY;

    fn app(answers: &[(&str, Value)]) -> App {
        let mut app = bare();
        fixture::world(&mut app);
        let mut answers = answers.to_vec();
        answers.push(("list_branches", json!({})));
        app.answers(&answers);
        app
    }

    fn repos() -> Value {
        json!([
            { "slug": "ada/dray", "description": "Agents", "path": DRAY },
            { "slug": "ada/engine", "description": "Notes on the Engine" },
            { "slug": "ada/copy", "path": "/home/ada/dray/copy" },
        ])
    }

    fn projects() -> Value {
        let one = |path: &str, at: &str| json!({ "path": path, "name": "x", "lastSelected": at });
        json!([one("/new", "2026-01-01T11:00:00Z"), one(DRAY, "2026-01-01T10:00:00Z")])
    }

    fn opened(answers: &[(&str, Value)]) -> App {
        let mut app = app(answers);
        app.act(Action::AttachProject(None), &mut Tx::default());
        app
    }

    fn slugs(app: &App) -> Vec<String> {
        state(app).unwrap().shown().iter().map(|r| r.slug.clone()).collect()
    }

    #[test]
    fn opening_reads_the_repositories_and_keeps_them_for_next_time() {
        let mut app = opened(&[("github_repos", repos())]);
        assert_eq!(slugs(&app).len(), 3);
        app.answers(&[]);
        open(&mut app, None);
        let a = state(&app).unwrap();
        assert_eq!(a.repos.as_ref().map(Vec::len), Some(3));
        assert!(matches!(a.refused, Some(Refused::Said(_))));
    }

    #[test]
    fn an_older_read_landing_late_is_dropped() {
        let mut app = opened(&[("github_repos", repos())]);
        let older = edit(&mut app).reads - 1;
        landed(&mut app, older, &None, Ok(json!([])));
        assert_eq!(slugs(&app).len(), 3);
    }

    #[test]
    fn a_clone_that_fails_lets_go_and_says_why() {
        let mut app = opened(&[("github_repos", repos())]);
        pick(&mut app, "ada/engine");
        submit(&mut app);
        let a = state(&app).unwrap();
        assert!(a.cloning.is_none() && a.failure.is_some() && a.ready());
    }

    #[test]
    fn a_clone_that_ends_after_closing_still_picks_the_project() {
        let mut app = opened(&[("github_repos", repos())]);
        edit(&mut app).cloning = Some("ada/engine".into());
        close(&mut app);
        cloned(&mut app, &None, Ok(projects()), &mut Tx::default());
        assert!(edit(&mut app).cloning.is_none() && state(&app).is_none());
        assert_eq!(app.part_mut::<Heard>().0, [Action::PickProject(Some("/new".into()))]);
    }

    #[test]
    fn closing_takes_the_server_menu_too() {
        let mut app = opened(&[("github_repos", repos())]);
        app.open_menu(SERVERS, ui_base::kit::At::Key(SERVERS.into(), rune::Side::Bottom));
        close(&mut app);
        assert!(app.menu.is_none());
    }

    #[test]
    fn the_search_reads_names_and_descriptions_in_any_case() {
        let mut app = opened(&[("github_repos", repos())]);
        edit(&mut app).query = TextEdit::new("  NOTES ");
        assert_eq!(slugs(&app), ["ada/engine"]);
        edit(&mut app).query = TextEdit::new("copy");
        assert_eq!(slugs(&app), ["ada/copy"]);
    }

    #[test]
    fn a_pick_the_search_hides_cannot_be_attached() {
        let mut app = opened(&[("github_repos", repos())]);
        pick(&mut app, "ada/engine");
        assert!(state(&app).unwrap().ready());
        edit(&mut app).query = TextEdit::new("dray");
        assert!(!state(&app).unwrap().ready());
    }

    #[test]
    fn a_repository_already_here_is_added_and_not_cloned() {
        // `clone_github_repo` has no answer, so asking for it would fail.
        let mut app = opened(&[("github_repos", repos()), ("add_project", projects())]);
        pick(&mut app, "ada/copy");
        submit(&mut app);
        assert!(state(&app).is_none());
        assert_eq!(app.store.projects.len(), 2);
        assert_eq!(app.part_mut::<Heard>().0, [Action::PickProject(Some("/new".into()))]);
    }

    #[test]
    fn one_that_is_not_is_cloned() {
        let mut app = opened(&[("github_repos", repos()), ("clone_github_repo", projects())]);
        pick(&mut app, "ada/engine");
        submit(&mut app);
        assert!(state(&app).is_none());
        assert_eq!(edit(&mut app).cloning, None);
        assert_eq!(app.part_mut::<Heard>().0, [Action::PickProject(Some("/new".into()))]);
    }

    #[test]
    fn a_failure_stays_on_the_dialog_until_the_next_try() {
        let mut app = opened(&[("github_repos", repos())]);
        toggle_typing(&mut app, &mut Tx::default());
        submit(&mut app);
        assert_eq!(state(&app).unwrap().failure, None, "an empty path sends nothing");
        edit(&mut app).path = TextEdit::new(" ~/x ");
        submit(&mut app);
        assert!(state(&app).unwrap().failure.is_some());
        app.answers(&[("add_project", projects())]);
        submit(&mut app);
        assert!(state(&app).is_none());
        assert_eq!(edit(&mut app).failure, None);
    }

    #[test]
    fn picking_a_row_puts_the_path_field_away() {
        let mut app = opened(&[("github_repos", repos())]);
        toggle_typing(&mut app, &mut Tx::default());
        pick(&mut app, "ada/engine");
        assert!(!state(&app).unwrap().typing);
    }

    #[test]
    fn opening_again_resets_everything_but_a_clone_still_running() {
        let mut app = opened(&[("github_repos", repos())]);
        app.machines.servers.list = vec![server("vps", json!({}))];
        set_server(&mut app, Some("vps".into()));
        let a = edit(&mut app);
        a.cloning = Some("ada/engine".into());
        a.query = TextEdit::new("x");
        a.typing = true;
        a.failure = Some("no".into());
        close(&mut app);
        let mut said = |server: &str, slug: &str, line: &str| {
            let payload = json!({ "slug": slug, "line": line });
            app.heard_from(server, "clone_progress", payload, &mut Tx::default());
        };
        said("vps", "ada/engine", "Receiving");
        said("vps", "ada/other", "Nope");
        said("local", "ada/engine", "Not here");
        open(&mut app, None);
        let a = state(&app).unwrap();
        assert_eq!(a.server.as_deref(), Some("vps"));
        assert_eq!(a.progress, "Receiving");
        assert!(a.query.text.is_empty() && !a.typing && a.failure.is_none());

        edit(&mut app).cloning = None;
        open(&mut app, None);
        assert_eq!(state(&app).unwrap().server, None);
    }

    #[test]
    fn a_server_that_is_not_connected_opens_on_this_machine() {
        let mut app = app(&[("github_repos", repos())]);
        open(&mut app, Some("gone".into()));
        assert_eq!(state(&app).unwrap().server, None);
    }

    #[test]
    fn each_server_keeps_its_own_list_and_a_switch_drops_the_pick() {
        let mut app = opened(&[("github_repos", repos())]);
        pick(&mut app, "ada/engine");
        app.answer_elsewhere(|_, _, _| Ok(json!([{ "slug": "vps/only" }])));
        set_server(&mut app, Some("vps".into()));
        assert_eq!(slugs(&app), ["vps/only"]);
        assert_eq!(state(&app).unwrap().picked, None);
        app.answers(&[]);
        set_server(&mut app, None);
        assert_eq!(slugs(&app).len(), 3);
    }

    #[test]
    fn a_refusal_reads_as_its_cure_or_its_own_words() {
        let said = |s: &str| Refused::Said(s.into());
        assert_eq!(refusal(&json!({ "kind": "no_cli" })), Refused::Gh(gh::Missing::NoCli));
        let out = refusal(&json!({ "kind": "not_authenticated" }));
        assert_eq!(out, Refused::Gh(gh::Missing::LoggedOut));
        assert_eq!(
            refusal(&json!({ "kind": "other", "detail": "HTTP 502" })),
            said("HTTP 502")
        );
        assert_eq!(
            refusal(&json!({ "kind": "no_remote" })),
            said("Could not read repositories.")
        );
        assert_eq!(refusal(&json!("Dray is closing")), said("Dray is closing"));
    }

    #[test]
    fn an_attach_on_another_server_replaces_that_servers_projects_alone() {
        let mut app = opened(&[("github_repos", repos())]);
        app.machines.servers.list = vec![server("vps", json!({}))];
        let here = app.store.projects.len();
        app.answer_elsewhere(|_, cmd, _| match cmd {
            "add_project" => Ok(json!([{ "path": "/srv/app", "name": "app", "lastSelected": "2020-01-01T00:00:00Z" }])),
            _ => Ok(repos()),
        });
        add(&mut app, Some("vps".into()), "/srv/app".into());
        assert_eq!(app.store.projects.len(), here + 1);
        assert_eq!(app.store.project.as_deref(), Some("dray://vps/srv/app"));
        assert!(!edit(&mut app).open, "an attach that landed closes the dialog");
    }
}
