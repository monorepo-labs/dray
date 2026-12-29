//! Where a new task runs, among the picked project's checkouts and the reader's
//! own sandbox accounts (`MachineSelector.tsx`).
//!
//! A project only on this machine draws nothing: no name is what says local.
//! One checkout on a server is named with nothing to choose. A GitHub project
//! lists every machine: one without a checkout clones it on the send.
//!
//! The start boxes of the pull requests and issues pages draw it too, over their
//! own repo's checkouts ([`start`]).

use rune::{El, Icon, Tx, icon, row, text};
use ui_base::cloud::{BoatSize, ConnectedSandbox, github_slug};
use ui_base::dray_core::projects::Project;
use ui_base::icons::{Ink, dray, lucide};
use ui_base::kit::{Entry, Item, Menu, grow};
use ui_base::{Action, App, Shortcut, type_};
use ui_plugins::sandbox_icon;

use super::{LABEL, MACHINE, Trigger, drawn, glyph, ink, lit, said, tint, tip, words};
use crate::groups::{checkouts_of, in_space, key, next_checkout, sole_server};
use crate::paths::{
    LOCAL, NO_PROJECT_LABEL, attach_pick, attach_remote, basename, display, is_no_project, no_project, server_of,
};
use crate::state;

/// The start box's trigger.
const START: &str = "start/machine";

/// What the picker is over.
#[derive(Clone)]
struct Of {
    key: &'static str,
    path: String,
    projects: Vec<Project>,
}

impl Of {
    /// The project the next task starts in.
    fn next_task(app: &App) -> Option<Of> {
        Some(Of {
            key: MACHINE,
            path: state::project(app)?.into(),
            projects: in_space(app),
        })
    }

    fn pick(&self, app: &mut App, path: Option<String>, tx: &mut Tx) {
        if self.key == START {
            if let Some(path) = path {
                app.act(Action::PickStartMachine(path), tx);
            }
            return;
        }
        if path.is_some() {
            state::select(app, path);
        }
        state::settle(app);
    }
}

/// What the picker offers for the project picked.
struct Choices {
    current: Project,
    /// Checkouts, then the machines without one.
    rows: Vec<Project>,
    /// How many of `rows` are real checkouts.
    held: usize,
    /// `current` is one task's own machine: named, never listed.
    stranded: bool,
    accounts: Vec<ConnectedSandbox>,
    /// The account picked, in place of a row.
    on: Option<ConnectedSandbox>,
}

fn choices(app: &App, of: &Of) -> Option<Choices> {
    let path = of.path.as_str();
    let none = is_no_project(path);
    let stand_in = |path: String, name: &str, remote: Option<&str>| {
        let mut p = Project {
            path,
            name: name.into(),
            space: None,
            remote: None,
            runs_on: None,
            last_selected: String::new(),
            unknown: Default::default(),
        };
        p.remote = remote.map(Into::into);
        p
    };
    let servers = app.cloud.servers();
    let every = || {
        // One task's machine, or a bot's, is offered to no other.
        let servers = servers.iter().filter(|s| !s.cloud && !s.cloud_bot);
        std::iter::once((LOCAL, false)).chain(servers.map(|s| (s.id.as_str(), s.via.is_some())))
    };
    // No project runs in a scratch folder on any machine, so each is a checkout of it.
    let all: Vec<Project> = if none {
        every()
            .map(|(server, _)| stand_in(no_project(server), NO_PROJECT_LABEL, None))
            .collect()
    } else {
        checkouts_of(&of.projects, path)
    };
    let remote = all.iter().find_map(|p| p.remote.as_deref()).filter(|_| !none);
    let missing: Vec<Project> = match remote.filter(|r| github_slug(Some(r)).is_some()) {
        Some(remote) => every()
            .filter(|(server, via)| !via && !all.iter().any(|p| server_of(&p.path) == *server))
            .map(|(server, _)| stand_in(attach_pick(remote, server), &all[0].name, Some(remote)))
            .collect(),
        None => Vec::new(),
    };
    let current = all.iter().chain(&missing).find(|p| p.path == path)?.clone();
    let slug = github_slug(current.remote.as_deref()).is_some();
    let mut rows: Vec<Project> = all
        .into_iter()
        .filter(|p| !app.cloud.is_cloud(server_of(&p.path)))
        .collect();
    let held = rows.len();
    rows.extend(missing);
    let stranded = !rows.iter().any(|p| p.path == current.path);
    if stranded && rows.is_empty() {
        return None;
    }
    let mut accounts = match slug {
        true => app.cloud.sandboxes().to_vec(),
        false => Vec::new(),
    };
    accounts.retain(|a| a.account.connected);
    let on = app.cloud.sandbox_picked(key(&current));
    let on = on.and_then(|id| accounts.iter().find(|a| a.id == id).cloned());
    Some(Choices {
        current,
        rows,
        held,
        stranded,
        accounts,
        on,
    })
}

impl Choices {
    /// Nothing to choose between.
    fn only(&self) -> bool {
        !self.stranded && self.rows.len() == 1 && self.accounts.is_empty()
    }

    /// A checkout among the others: its machine, its folder where that machine
    /// holds two, and the folder alone where every one is here, unless a
    /// sandbox beside them makes this machine a choice to name.
    fn label(&self, app: &App, among: &[Project], checkout: &Project, folder: impl Fn(&str) -> String) -> String {
        let server = server_of(&checkout.path);
        let path = folder(display(&checkout.path));
        if sole_server(among) == Some(LOCAL) && self.accounts.is_empty() {
            return path;
        }
        let here = among.iter().filter(|p| server_of(&p.path) == server);
        match here.count() {
            2.. => format!("{} · {path}", app.cloud.server_name(server)),
            _ => app.cloud.server_name(server),
        }
    }
}

/// `MachineSelector.tsx`'s own, its light cut out of the lid.
static LAPTOP: Icon = Icon::svg(
    "new-task-laptop",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" d="M5 8h14a3 3 0 0 1 3 3v3a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3v-3a3 3 0 0 1 3-3Zm1 3.5a1 1 0 1 0 0 2a1 1 0 1 0 0-2Z"/><rect x="6" y="18.5" width="12" height="1.5" rx="0.75"/></svg>"#,
);

fn mark(server: &str) -> &'static Icon {
    if server == LOCAL { &LAPTOP } else { &dray::SERVER_FILLED }
}

fn sandbox_mark(app: &App, account: &ConnectedSandbox, ink: Ink) -> El {
    let provider = account.provider.as_str();
    let name = app.cloud.provider_label(provider);
    sandbox_icon(app, provider, &name, 14.0, ink)
}

pub fn trigger(app: &App) -> Option<El> {
    picker(app, Of::next_task(app)?)
}

/// A start box's picker, its menu with it.
pub fn start(app: &App, checkouts: &[Project], path: &str) -> Option<El> {
    let of = Of {
        key: START,
        path: path.into(),
        projects: checkouts.to_vec(),
    };
    float(app, &of);
    picker(app, of)
}

fn picker(app: &App, of: Of) -> Option<El> {
    let c = choices(app, &of)?;
    let key = of.key;
    let server = server_of(&c.current.path);
    let only = c.only();
    if only && server == LOCAL {
        return None;
    }
    let (glyph, label, name) = match &c.on {
        Some(account) => {
            let name = app.cloud.sandbox_label(&account.id);
            let sizes = app.cloud.boat_sizes(&account.id);
            let size = sizes.as_ref().and_then(|s| s.sizes.iter().find(|z| z.id == s.picked));
            let glyph = sandbox_mark(app, account, tint(app, key));
            (glyph, sized(app, key, &name, size), name)
        }
        None => {
            // A task's own machine is no row, but it is among its project's.
            let mut among = c.rows.clone();
            among.extend(c.stranded.then(|| c.current.clone()));
            let name = c.label(app, &among, &c.current, |path| basename(path).into());
            (glyph(app, key, mark(server)), words(app, key, name.clone()), name)
        }
    };
    let trigger = Trigger {
        key,
        glyph,
        label,
        name: &name,
        max: 160.0,
        disabled: only,
    };
    if only {
        return Some(trigger.build(app));
    }
    let e = trigger.opens(app, move |app| {
        for account in choices(app, &of).map_or(Vec::new(), |c| c.accounts) {
            let read = app.cloud.refresh_boat_sizes(&account.id);
            app.cloud.runner().spawn(read);
        }
    });
    // On No project the chord does nothing and the hint still shows, as in React.
    Some(
        match next_checkout(&c.rows[..c.held], &c.current.path, |s| state::offered(app, s)) {
            Some(_) => tip(app, key, e, "Next server", Shortcut::ServerNext),
            None => e,
        },
    )
}

/// A machine picked at a size, short: its vCPUs and GB beside their icons.
fn sized(app: &App, key: &str, label: &str, size: Option<&BoatSize>) -> El {
    let part = |glyph, n: u32| {
        let quiet = icon(glyph, 14.0).color(app.look().c.muted_foreground);
        let count = ink(app, key, text(n.to_string()).font(LABEL));
        [quiet.ml(4.0), count]
    };
    let parts = size.map(|z| [part(&lucide::CPU, z.vcpu), part(&lucide::MEMORY_STICK, z.memory_gb)]);
    row()
        .shrink()
        .items_center()
        .gap(4.0)
        .child(words(app, key, label))
        .children(parts.into_iter().flatten().flatten())
}

pub fn menu(app: &App) {
    if let Some(of) = Of::next_task(app) {
        float(app, &of);
    }
}

fn float(app: &App, of: &Of) {
    let Some(open) = app.menu(of.key) else { return };
    let Some(c) = choices(app, of) else { return };
    let look = app.look();
    let quiet = look.c.muted_foreground;
    let line = || row().gap(8.0);

    let mut entries: Vec<Entry<App>> = Vec::new();
    for checkout in &c.rows {
        let server = server_of(&checkout.path);
        let up = app.cloud.server_connected(server);
        let missing = attach_remote(&checkout.path).is_some();
        let label = c.label(app, &c.rows, checkout, |path| path.into());
        let aside = match (up, missing) {
            (false, _) => Some(said(look, "disconnected").dim(0.7)),
            (true, true) => Some(lit(look, text("Project not here yet").font(type_::UI).color(quiet))),
            _ => None,
        };
        let mut content = line()
            .child(lit(look, icon(mark(server), 14.0).color(quiet)))
            .child(said(look, label.clone()).truncate());
        if let Some(aside) = aside {
            content = content.child(grow()).child(row().pl(4.0).child(aside));
        }
        let picked = c.on.is_none() && checkout.path == c.current.path;
        let mut item = Item::new(label)
            .drawn(drawn(look, content, picked, false))
            .checked(picked)
            .disabled(!up);
        if !missing && !is_no_project(&checkout.path) {
            item = item.title(display(&checkout.path));
        }
        let (of, path) = (of.clone(), checkout.path.clone());
        entries.push(
            item.on_select(move |app: &mut App, tx: &mut Tx| choose(app, &of, None, Some(path.clone()), tx))
                .into(),
        );
    }
    for account in &c.accounts {
        let label = app.cloud.sandbox_label(&account.id);
        let picked = c.on.as_ref().is_some_and(|on| on.id == account.id);
        let mark = sandbox_mark(app, account, Ink::lit(quiet, look.var("--accent-foreground")));
        let (of, whole) = (of.clone(), account.id.clone());
        let choose = move |app: &mut App, tx: &mut Tx| choose(app, &of, Some(whole.clone()), None, tx);
        let sizes = app.cloud.boat_sizes(&account.id).filter(|s| !s.sizes.is_empty());
        let content = line().child(mark).child(said(look, label.clone()).truncate());
        let Some(sizes) = sizes else {
            let item = Item::new(label).drawn(drawn(look, content, picked, false));
            entries.push(item.checked(picked).on_select(choose).into());
            continue;
        };
        // Its sizes hang off it, and a click takes the account at the last one.
        let end = if picked {
            icon(&lucide::CHECK, 14.0)
        } else {
            icon(&lucide::CHEVRON_RIGHT, 16.0)
        };
        let end = lit(look, end.color(look.var("--popover-foreground")));
        let content = content.w_full().items_center().px(6.0).py(4.0);
        let item = Item::new(label).drawn(content.child(grow()).child(end));
        let rows = sizes.sizes.iter().map(|size| {
            let item = match picked && size.id == sizes.picked {
                true => {
                    let ink = look.var("--popover-foreground");
                    Item::new(&size.name).trail(lit(look, icon(&lucide::CHECK, 14.0).color(ink)))
                }
                false => Item::new(&size.name),
            };
            let (id, size) = (account.id.clone(), size.id.clone());
            let choose = choose.clone();
            item.on_select(move |app: &mut App, tx: &mut Tx| {
                app.cloud.set_boat_size(&id, &size);
                choose(app, tx);
            })
            .into()
        });
        let rows = rows.collect();
        entries.push(
            item.pointer()
                .on_select(choose.clone())
                .submenu(rows)
                .submenu_min_width(208.0)
                .into(),
        );
    }
    let menu = Menu::new(format!("{}-menu", of.key), open.at.clone(), entries)
        .auto_width()
        .min_width(240.0)
        .max_width(384.0)
        .ui_text()
        .submenus(open.sub.clone(), |app: &mut App, sub| {
            if let Some(open) = &mut app.menu {
                open.sub = sub;
            }
        });
    app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
}

/// A checkout, or a sandbox account. Each is one answer to where the task runs,
/// so picking one drops the other.
fn choose(app: &mut App, of: &Of, account: Option<String>, path: Option<String>, tx: &mut Tx) {
    let Some(c) = choices(app, of) else { return };
    app.cloud.set_sandbox_pick(key(&c.current), account.as_deref());
    // A sandbox clones a real checkout's remote, which a pick still on a
    // machine without one would never reach.
    let stuck = path.is_none() && attach_remote(&c.current.path).is_some();
    let real = || state::last_used(app, &c.rows[..c.held]).filter(|_| stuck);
    let path = path.or_else(real);
    of.pick(app, path, tx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewTask;
    use ui_base::cloud::{Server, ServerStatus};
    use ui_base::{Part, fixture};

    const REMOTE: &str = "github.com/ada/dray";
    const THERE: &str = "dray://box/srv/dray";

    /// Stands for the page whose start box it is.
    struct Page;

    #[derive(Default)]
    struct Picked(Vec<String>);

    impl Part for Page {
        fn id(&self) -> &'static str {
            "page"
        }

        fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
            let Action::PickStartMachine(path) = action else {
                return false;
            };
            app.part_mut::<Picked>().0.push(path.clone());
            true
        }
    }

    fn app() -> App {
        let mut app = App::with_parts(&[&NewTask, &Page]);
        fixture::world(&mut app);
        let up = |id: &str, status| Server {
            id: id.into(),
            name: id.into(),
            on: true,
            status,
            ..Server::default()
        };
        app.cloud.set_servers(vec![
            up("box", ServerStatus::Connected),
            up("off", ServerStatus::Disconnected),
        ]);
        app
    }

    fn over(path: &str, checkouts: &[&str]) -> Of {
        let one = |path: &&str| {
            let mut p = ui_base::store::fixture::project(path);
            p.remote = Some(REMOTE.into());
            p
        };
        Of {
            key: START,
            path: path.into(),
            projects: checkouts.iter().map(one).collect(),
        }
    }

    #[test]
    fn a_start_box_lists_its_own_checkouts_and_names_one_that_is_down() {
        let app = app();
        let c = choices(&app, &over(THERE, &[fixture::DRAY, THERE])).unwrap();
        let rows: Vec<_> = c.rows.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(rows, [fixture::DRAY, THERE, "dray://off/:attach/github.com/ada/dray"]);
        assert_eq!((c.held, c.current.path.as_str()), (2, THERE));
    }

    #[test]
    fn a_start_boxs_pick_goes_to_its_page_and_leaves_the_next_task_alone() {
        let mut app = app();
        app.store.project = Some(fixture::SITE.into());
        let of = over(fixture::DRAY, &[fixture::DRAY, THERE]);
        choose(&mut app, &of, None, Some(THERE.into()), &mut Tx::default());
        assert_eq!(app.part_mut::<Picked>().0, [THERE]);
        assert_eq!(app.store.project.as_deref(), Some(fixture::SITE));
    }

    #[test]
    fn a_start_box_with_nowhere_else_to_run_draws_no_picker() {
        let app = app();
        app.cloud.set_servers(Vec::new());
        assert!(start(&app, &over("", &[fixture::DRAY]).projects, fixture::DRAY).is_none());
        // A Linear issue's project is not known yet.
        assert!(start(&app, &[], "").is_none());
    }
}
