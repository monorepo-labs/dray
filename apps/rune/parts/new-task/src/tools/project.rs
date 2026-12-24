//! Which project (`ProjectSelector.tsx`). Picking one picks the machine it was
//! last used on, and the machine picker beside it is where that is changed.

use rune::{El, Tx, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Entry, Item, Menu};
use ui_base::{Action, App, Shortcut, fade};

use super::{LABEL, PROJECT, Trigger, below, glyph, said, tip, words};
use crate::groups::{Group, group, sole_server};
use crate::paths::{LOCAL, NO_PROJECT_LABEL, attach_remote, basename, display, is_no_project, no_project, server_of};
use crate::{marks, state};

/// The group the picked path is in.
fn picked(app: &App) -> Option<Group> {
    let path = state::start(app).project.as_deref()?;
    let holds = |g: &Group| match attach_remote(path) {
        Some(remote) => g.key == remote,
        None => g.checkouts.iter().any(|p| p.path == path),
    };
    group(&app.store.projects).into_iter().find(holds)
}

pub fn trigger(app: &App) -> El {
    let m = &state::of(app).machines;
    let value = state::start(app).project.as_deref();
    let own = picked(app);
    let label = match value {
        None => "Attach project".to_string(),
        Some(path) if is_no_project(path) => NO_PROJECT_LABEL.into(),
        Some(path) => match &own {
            Some(group) => group.name.clone(),
            None => basename(display(path)).into(),
        },
    };
    // The machine picker names an attached project's machine, so this is only
    // for a path nothing lists any more.
    let trailing = value
        .filter(|p| own.is_none() && !is_no_project(p) && server_of(p) != LOCAL)
        .map(|p| format!("-{}", m.name(server_of(p))));
    let mark = if value.is_some() {
        &marks::FOLDER
    } else {
        &lucide::FOLDER_PLUS
    };
    let said = trailing.map(|t| {
        text(t)
            .font(LABEL)
            .color(fade(app.look().c.muted_foreground, 0.5))
            .truncate()
    });
    let e = Trigger {
        key: PROJECT,
        glyph: glyph(app, PROJECT, mark),
        label: row().shrink().child(words(app, PROJECT, label.clone())).children(said),
        name: &label,
        max: 160.0,
        disabled: false,
    }
    .build(app)
    .on_press(|app: &mut App| app.open_menu(PROJECT, below(PROJECT)));
    // The chord steps to the next project, so it says nothing where there is none.
    if group(&app.store.projects).len() > 1 {
        tip(app, e, "Next project", Shortcut::ProjectNext)
    } else {
        e
    }
}

pub fn menu(app: &App) {
    let Some(open) = app.menu(PROJECT) else { return };
    let look = app.look();
    let m = &state::of(app).machines;
    let value = state::start(app).project.as_deref();
    let none = value.is_some_and(is_no_project);
    let own = picked(app).map(|g| g.key);

    let mut entries: Vec<Entry<App>> = vec![
        Item::new(NO_PROJECT_LABEL)
            .checked(none)
            .on_select(|app: &mut App, tx: &mut Tx| {
                // Stays on the machine already picked, where it can still send.
                let server = state::start(app).project.as_deref().map_or(LOCAL, server_of);
                let offered = state::of(app).machines.offered(server);
                let server = if offered { server } else { LOCAL }.to_string();
                pick(app, Some(no_project(&server)), tx);
            })
            .into(),
    ];
    for group in group(&app.store.projects) {
        let up = group.checkouts.iter().any(|p| m.connected(server_of(&p.path)));
        let label = match sole_server(&group.checkouts) {
            Some(server) if server != LOCAL => format!("{}-{}", group.name, m.name(server)),
            _ => group.name.clone(),
        };
        let mut line = row().items_center().child(said(look, label.clone()).truncate());
        if !up {
            let down = said(look, "disconnected").dim(0.7);
            line = line.child(ui_base::kit::grow()).child(row().pl(12.0).child(down));
        }
        // Two projects can share a folder's name, so the path is a hover away.
        if let [only] = group.checkouts.as_slice() {
            line = line
                .help(display(&only.path))
                .help_side(rune::Side::Right)
                .help_delay(super::TITLE_DELAY);
        }
        entries.push(
            Item::new(label)
                .content(line)
                .checked(own.as_ref() == Some(&group.key))
                .disabled(!up)
                .on_select(move |app: &mut App, tx: &mut Tx| {
                    let path = state::last_used(app, &group);
                    pick(app, path, tx);
                })
                .into(),
        );
    }
    entries.push(
        Item::new("Attach project…")
            .icon(&lucide::FOLDER_PLUS)
            .on_select(|app: &mut App, tx: &mut Tx| app.act(Action::AttachProject, tx))
            .into(),
    );
    let menu = Menu::new(PROJECT_MENU, open.at.clone(), entries)
        .width_from(208.0)
        .ui_text();
    app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
}

const PROJECT_MENU: &str = "new-task/project-menu";

fn pick(app: &mut App, path: Option<String>, tx: &mut Tx) {
    state::select(app, path);
    state::settle(app, tx);
}
