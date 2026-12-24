//! Where a new task runs, among the picked project's checkouts and the reader's
//! own sandbox accounts (`MachineSelector.tsx`).
//!
//! A project only on this machine draws nothing: no name is what says local.
//! One checkout on a server is named with nothing to choose. A GitHub project
//! lists every machine: one without a checkout clones it on the send.

use rune::{El, Icon, Tx, icon, row, text};
use ui_base::cloud::{BoatSize, ConnectedSandbox, github_slug};
use ui_base::dray_core::projects::Project;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Entry, Item, Menu, grow};
use ui_base::{App, Shortcut, type_};

use super::{LABEL, MACHINE, Trigger, drawn, glyph, ink, lit, said, tip, words};
use crate::groups::{checkouts_of, in_space, key, next_checkout, sole_server};
use crate::marks;
use crate::paths::{
    LOCAL, NO_PROJECT_LABEL, attach_pick, attach_remote, basename, display, is_no_project, no_project, server_of,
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
    accounts: Vec<ConnectedSandbox>,
    /// The account picked, in place of a row.
    on: Option<ConnectedSandbox>,
}

fn choices(app: &App) -> Option<Choices> {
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
        checkouts_of(&in_space(app), path)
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

fn mark(server: &str) -> &'static Icon {
    if server == LOCAL {
        &marks::LAPTOP
    } else {
        &marks::SERVER
    }
}

/// A provider's own mark, else its name's first letter on a tile.
fn sandbox_mark(app: &App, account: &ConnectedSandbox, tint: impl Fn(El) -> El) -> El {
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
            let name = app.cloud.provider_label(plugin).to_uppercase();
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
            let glyph = sandbox_mark(app, account, |e| ink(app, MACHINE, e));
            (glyph, sized(app, &name, size), name)
        }
        None => {
            // A task's own machine is no row, but it is among its project's.
            let mut among = c.rows.clone();
            among.extend(c.stranded.then(|| c.current.clone()));
            let name = c.label(app, &among, &c.current, |path| basename(path).into());
            (
                glyph(app, MACHINE, mark(server)),
                words(app, MACHINE, name.clone()),
                name,
            )
        }
    };
    let trigger = Trigger {
        key: MACHINE,
        glyph,
        label,
        name: &name,
        max: 160.0,
        disabled: only,
    };
    if only {
        return Some(trigger.build(app));
    }
    let e = trigger.opens(app, |app| {
        for account in choices(app).map_or(Vec::new(), |c| c.accounts) {
            let read = app.cloud.refresh_boat_sizes(&account.id);
            app.cloud.runner().spawn(read);
        }
    });
    // On No project the chord does nothing and the hint still shows, as in React.
    Some(
        match next_checkout(&c.rows[..c.held], &c.current.path, |s| state::offered(app, s)) {
            Some(_) => tip(app, e, "Next server", Shortcut::ServerNext),
            None => e,
        },
    )
}

/// A machine picked at a size, short: its vCPUs and GB beside their icons.
fn sized(app: &App, label: &str, size: Option<&BoatSize>) -> El {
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
        let path = checkout.path.clone();
        entries.push(
            item.on_select(move |app: &mut App, _: &mut Tx| choose(app, None, Some(path.clone())))
                .into(),
        );
    }
    for account in &c.accounts {
        let label = app.cloud.sandbox_label(&account.id);
        let picked = c.on.as_ref().is_some_and(|on| on.id == account.id);
        let mark = sandbox_mark(app, account, |e| lit(look, e.color(quiet)));
        let whole = account.id.clone();
        let choose = move |app: &mut App, _: &mut Tx| choose(app, Some(whole.clone()), None);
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
    let menu = Menu::new("new-task/machine-menu", open.at.clone(), entries)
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
fn choose(app: &mut App, account: Option<String>, path: Option<String>) {
    let Some(c) = choices(app) else { return };
    app.cloud.set_sandbox_pick(key(&c.current), account.as_deref());
    // A sandbox clones a real checkout's remote, which a pick still on a
    // machine without one would never reach.
    let stuck = path.is_none() && attach_remote(&c.current.path).is_some();
    let real = || state::last_used(app, &c.rows[..c.held]).filter(|_| stuck);
    if let Some(path) = path.or_else(real) {
        state::select(app, Some(path));
    }
    state::settle(app);
}
