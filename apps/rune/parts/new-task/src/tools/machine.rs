//! Where a new task runs, among the picked project's checkouts and the reader's
//! own sandbox accounts (`MachineSelector.tsx`).
//!
//! A project only on this machine draws nothing: no name is what says local.
//! One checkout on a server is named with nothing to choose. A GitHub project
//! lists every machine: one without a checkout clones it on the send.

use rune::{El, Icon, Tx, icon, row, text};
use ui_base::dray_core::projects::Project;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Entry, Item, Menu, grow};
use ui_base::{App, Shortcut, type_};

use super::{LABEL, MACHINE, Trigger, below, glyph, ink, lit, said, tip, words};
use crate::groups::{checkouts_of, key, last_used, next_checkout, sole_server};
use crate::machines::{self, Account, Machines, Size};
use crate::marks;
use crate::paths::{
    LOCAL, NO_PROJECT_LABEL, attach_pick, attach_remote, basename, display, github_slug, is_no_project, no_project,
    server_of,
};
use crate::state;

/// What the picker offers for the project picked.
struct Choices {
    current: Project,
    /// Checkouts, then the machines without one.
    rows: Vec<Project>,
    /// How many of `rows` are real checkouts.
    held: usize,
    /// `current` is one task's own machine: named, never listed.
    stranded: bool,
    accounts: Vec<Account>,
    /// The account picked, in place of a row.
    on: Option<Account>,
}

fn choices(app: &App) -> Option<Choices> {
    let m = &state::of(app).machines;
    let path = state::start(app).project.as_deref()?;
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
    let every = || {
        let servers = m.servers.iter().filter(|s| !s.cloud);
        std::iter::once((LOCAL, false)).chain(servers.map(|s| (s.id.as_str(), s.via)))
    };
    // No project runs in a scratch folder on any machine, so each is a checkout of it.
    let all: Vec<Project> = if none {
        every()
            .map(|(server, _)| stand_in(no_project(server), NO_PROJECT_LABEL, None))
            .collect()
    } else {
        checkouts_of(&app.store.projects, path)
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
    let mut rows: Vec<Project> = all.into_iter().filter(|p| !m.cloud(server_of(&p.path))).collect();
    let held = rows.len();
    rows.extend(missing);
    let stranded = !rows.iter().any(|p| p.path == current.path);
    if stranded && rows.is_empty() {
        return None;
    }
    let accounts = if slug { m.accounts.clone() } else { Vec::new() };
    let on = machines::picked(&app.prefs, key(&current));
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
    fn label(&self, m: &Machines, among: &[Project], checkout: &Project, folder: impl Fn(&str) -> String) -> String {
        let server = server_of(&checkout.path);
        let path = folder(display(&checkout.path));
        if sole_server(among) == Some(LOCAL) && self.accounts.is_empty() {
            return path;
        }
        let here = among.iter().filter(|p| server_of(&p.path) == server);
        match here.count() {
            2.. => format!("{} · {path}", m.name(server)),
            _ => m.name(server).into(),
        }
    }
}

fn mark(server: &str) -> &'static Icon {
    if server == LOCAL {
        &marks::LAPTOP
    } else {
        &marks::SERVER
    }
}

/// A provider's own mark, else its name's first letter on a tile.
fn sandbox_mark(app: &App, account: &Account, tint: impl Fn(El) -> El) -> El {
    let card = app.look().c.card;
    let tile = |e: El| row().size(14.0, 14.0).center().child(e);
    let two = |back: &'static Icon, front: &'static Icon| {
        let front = icon(front, 14.0).color(card).pin(Some(0.0), Some(0.0), None, None);
        tile(tint(icon(back, 14.0))).child(front)
    };
    match account.provider.as_str() {
        "boat" => tint(icon(&dray::BOAT, 14.0)),
        "instabox" => two(&marks::CUBE, &marks::CUBE_EDGES),
        "agent37" => two(&marks::TILE, &marks::TILE_PROMPT),
        "e2b" => two(&marks::TILE, &marks::TILE_BRACKETS),
        plugin => {
            let name = state::of(app).machines.provider(plugin).to_uppercase();
            let letter = text(name.chars().take(1).collect::<String>())
                .font(rune::TextStyle {
                    line_height: 10.0,
                    ..rune::TextStyle::new(8.2, 700.0)
                })
                .color(card);
            let letter = row().center().child(letter);
            let letter = letter.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
            tile(tint(icon(&marks::TILE, 14.0))).child(letter)
        }
    }
}

pub fn trigger(app: &App) -> Option<El> {
    let c = choices(app)?;
    let m = &state::of(app).machines;
    let server = server_of(&c.current.path);
    let only = c.only();
    if only && server == LOCAL {
        return None;
    }
    let (glyph, label, name) = match &c.on {
        Some(account) => {
            let name = m.account_label(account);
            let size = m.sizes.get(&account.id).and_then(|s| s.current());
            let glyph = sandbox_mark(app, account, |e| ink(app, MACHINE, e));
            (glyph, sized(app, &name, size), name)
        }
        None => {
            // A task's own machine is no row, but it is among its project's.
            let mut among = c.rows.clone();
            among.extend(c.stranded.then(|| c.current.clone()));
            let name = c.label(m, &among, &c.current, |path| basename(path).into());
            (
                glyph(app, MACHINE, mark(server)),
                words(app, MACHINE, name.clone()),
                name,
            )
        }
    };
    let e = Trigger {
        key: MACHINE,
        glyph,
        label,
        name: &name,
        max: 160.0,
        disabled: only,
    }
    .build(app);
    if only {
        return Some(e);
    }
    let e = e.on_press(|app: &mut App| {
        app.open_menu(MACHINE, below(MACHINE));
        let accounts = choices(app).map_or(Vec::new(), |c| c.accounts);
        for account in accounts {
            machines::refresh_sizes(app, &account.id, state::settle);
        }
    });
    // On No project the chord does nothing and the hint still shows, as in React.
    Some(
        match next_checkout(&c.rows[..c.held], &c.current.path, |s| m.offered(s)) {
            Some(_) => tip(app, e, "Next server", Shortcut::ServerNext),
            None => e,
        },
    )
}

/// A machine picked at a size, short: its vCPUs and GB beside their icons.
fn sized(app: &App, label: &str, size: Option<&Size>) -> El {
    let part = |glyph, n: u32| {
        let quiet = icon(glyph, 14.0).color(app.look().c.muted_foreground);
        let count = ink(app, MACHINE, text(n.to_string()).font(LABEL));
        [quiet.ml(4.0), count]
    };
    let parts = size.map(|z| [part(&lucide::CPU, z.vcpu), part(&lucide::MEMORY_STICK, z.memory_gb)]);
    row()
        .shrink()
        .items_center()
        .gap(4.0)
        .child(words(app, MACHINE, label))
        .children(parts.into_iter().flatten().flatten())
}

pub fn menu(app: &App) {
    let Some(open) = app.menu(MACHINE) else { return };
    let Some(c) = choices(app) else { return };
    let look = app.look();
    let m = &state::of(app).machines;
    let quiet = look.c.muted_foreground;
    let line = || row().items_center().gap(8.0);

    let mut entries: Vec<Entry<App>> = Vec::new();
    for checkout in &c.rows {
        let server = server_of(&checkout.path);
        let up = m.connected(server);
        let missing = attach_remote(&checkout.path).is_some();
        let label = c.label(m, &c.rows, checkout, |path| path.into());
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
        if !missing && !is_no_project(&checkout.path) {
            content = content
                .help(display(&checkout.path))
                .help_side(rune::Side::Right)
                .help_delay(super::TITLE_DELAY);
        }
        let path = checkout.path.clone();
        entries.push(
            Item::new(label)
                .content(content)
                .tight()
                .checked(c.on.is_none() && checkout.path == c.current.path)
                .disabled(!up)
                .on_select(move |app: &mut App, _: &mut Tx| choose(app, None, Some(path.clone())))
                .into(),
        );
    }
    for account in &c.accounts {
        let label = m.account_label(account);
        let picked = c.on.as_ref().is_some_and(|on| on.id == account.id);
        let content = line()
            .child(sandbox_mark(app, account, |e| lit(look, e.color(quiet))))
            .child(said(look, label.clone()).truncate());
        let sizes = m.sizes.get(&account.id).filter(|s| !s.sizes.is_empty());
        let (id, whole) = (account.id.clone(), account.id.clone());
        let mut item = Item::new(label)
            .content(content)
            .tight()
            .checked(picked)
            .on_select(move |app: &mut App, _: &mut Tx| choose(app, Some(whole.clone()), None));
        if let Some(sizes) = sizes {
            let rows = sizes.sizes.iter().map(|size| {
                let at = picked && size.id == sizes.picked;
                let check = icon(&lucide::CHECK, 14.0);
                let check = check.color(if at {
                    look.var("--popover-foreground")
                } else {
                    rune::Color::TRANSPARENT
                });
                let content = row()
                    .items_center()
                    .gap(12.0)
                    .child(said(look, size.name.clone()))
                    .child(grow())
                    .child(check);
                let (id, size) = (id.clone(), size.id.clone());
                Item::new(&size)
                    .content(content)
                    .on_select(move |app: &mut App, _: &mut Tx| {
                        machines::set_size(app, &id, &size, state::settle);
                        choose(app, Some(id.clone()), None);
                    })
                    .into()
            });
            item = item.submenu(rows.collect()).submenu_width(208.0);
        }
        entries.push(item.into());
    }
    let menu = Menu::new("new-task/machine-menu", open.at.clone(), entries)
        .width_between(240.0, 384.0)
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
fn choose(app: &mut App, account: Option<String>, path: Option<String>) {
    let Some(c) = choices(app) else { return };
    machines::pick(&mut app.prefs, key(&c.current), account.as_deref());
    // A sandbox clones a real checkout's remote, which a pick still on a
    // machine without one would never reach.
    let stuck = path.is_none() && attach_remote(&c.current.path).is_some();
    let m = &state::of(app).machines;
    let real = last_used(&c.rows[..c.held], |s| m.offered(s), |s| m.cloud(s)).map(|p| p.path.clone());
    if let Some(path) = path.or(real.filter(|_| stuck)) {
        state::select(app, Some(path));
    }
    state::settle(app);
}
