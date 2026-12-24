//! A task's menu, the same one from a right-click and from More (`RowMenu` in
//! `Sidebar.tsx`).

use rune::Tx;
use ui_base::icons::lucide;
use ui_base::kit::{At, Entry, Item, Menu};
use ui_base::{Action, App, Page, Value, json};

use crate::{State, row, state};
use ui_base::store::Store;
use ui_base::store::crew::CrewRow;

pub fn id(session: &str) -> String {
    format!("task-menu/{session}")
}

pub fn open(app: &mut App, session: &str, at: At) {
    app.part_mut::<State>().armed = None;
    app.open_menu(id(session), at);
}

/// Draws the menu that is up, where it is one of these tasks'.
pub fn float(app: &App, rows: &[CrewRow]) {
    let Some(open) = app.menu.as_ref() else { return };
    if let Some(r) = rows.iter().find(|r| open.id == id(&r.item.session_id)) {
        about(app, r, open);
    }
}

fn about(app: &App, r: &CrewRow, open: &ui_base::OpenMenu) {
    let id = &r.item.session_id;
    let entries = if state(app).armed.as_ref() == Some(id) {
        vec![confirm(id)]
    } else {
        items(r)
    };
    let menu = Menu::new(open.id.clone(), open.at.clone(), entries)
        .width(160.0)
        .ui_text()
        .submenus(open.sub.clone(), |app: &mut App, sub| {
            if let Some(open) = &mut app.menu {
                open.sub = sub;
            }
        });
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

fn confirm(id: &str) -> Entry<App> {
    let gone = id.to_string();
    let delete = Item::new("Delete")
        .danger()
        .on_select(move |app: &mut App, _: &mut Tx| {
            delete(app, gone.clone());
        });
    Entry::Confirm("Are you sure?".into(), [Item::new("Cancel"), delete])
}

fn items(r: &CrewRow) -> Vec<Entry<App>> {
    let (item, id) = (r.item, r.item.session_id.clone());
    let flags = |flags: Value| {
        let id = id.clone();
        move |app: &mut App, _: &mut Tx| {
            let at = (app.nav.page, app.nav.session.clone());
            app.write_flags(&id, flags.clone(), move |app, reply, tx| {
                if let Err(e) = reply {
                    crate::fail_unless_left(app, &at, &e, tx);
                }
            });
        }
    };
    let mut entries = vec![
        Item::new("Fork")
            .icon(&lucide::GIT_BRANCH_PLUS)
            .disabled(r.busy)
            .submenu(forks(r))
            .into(),
    ];
    let pin = if item.aside && !item.pinned {
        json!({ "pinned": true, "aside": false })
    } else {
        json!({ "pinned": !item.pinned })
    };
    entries.push(
        Item::new(if item.pinned { "Unpin" } else { "Pin" })
            .icon(&lucide::PIN)
            .on_select(flags(pin))
            .into(),
    );
    entries.push(if item.aside {
        let back = flags(json!({ "aside": false }));
        Item::new("Bring back")
            .icon(&lucide::ARCHIVE_RESTORE)
            .on_select(back)
            .into()
    } else {
        // Setting aside unpins, or the row would stay up top.
        let aside = flags(json!({ "aside": true, "pinned": false }));
        Item::new("Set aside").icon(&lucide::ARCHIVE).on_select(aside).into()
    });
    if !r.busy {
        let done = id.clone();
        let settle = Item::new("Settle").icon(&lucide::CHECK);
        entries.push(
            settle
                .on_select(move |app: &mut App, _: &mut Tx| row::settle(app, &done))
                .into(),
        );
    }
    let child = id.clone();
    let from = if r.parent.is_some() {
        "Detach from parent"
    } else {
        "Detach from bot"
    };
    entries.push(
        Item::new(from)
            .icon(&lucide::UNLINK)
            .on_select(move |app: &mut App, _: &mut Tx| {
                crate::ask(app, "detach_session", json!({ "sessionId": child }), |_, _, _| {});
            })
            .into(),
    );
    entries.push(
        Item::new("Delete")
            .icon(&lucide::TRASH2)
            .danger()
            .keep_open()
            .on_select(move |app: &mut App, _: &mut Tx| app.part_mut::<State>().armed = Some(id.clone()))
            .into(),
    );
    entries
}

/// The ways to fork, numbered as they are drawn. OpenCode and the agents under
/// ACP keep their own transcripts by folder, so the server refuses to move one.
fn forks(r: &CrewRow) -> Vec<Entry<App>> {
    let harness = json!(r.item.harness);
    let harness = harness.as_str().unwrap_or_default();
    let moves = harness != "opencode" && !harness.starts_with("acp:");
    [("Fork in new worktree", true), ("Fork here", false)]
        .into_iter()
        .filter(|(_, worktree)| moves || !worktree)
        .zip(1..)
        .map(|((label, worktree), digit)| {
            let id = r.item.session_id.clone();
            Item::new(label)
                .digit(digit)
                .on_select(move |app: &mut App, _: &mut Tx| fork(app, &id, worktree))
                .into()
        })
        .collect()
}

fn fork(app: &mut App, id: &str, worktree: bool) {
    // The app names a fork, as it names every session it makes.
    let fork = ui_base::new_id();
    let args = json!({ "sessionId": id, "forkId": fork, "worktree": worktree });
    crate::ask(app, "fork_session", args, move |app, _, tx| {
        app.act(Action::Open(fork), tx);
    });
}

pub fn delete(app: &mut App, id: String) {
    let gone = id.clone();
    let delete = move |store: &mut Store, then| store.delete(&gone, then);
    app.chats_then(delete, move |app, went, tx| {
        // The reader may have opened it while it was going.
        if went && app.nav.session.as_ref() == Some(&id) {
            app.nav.session = None;
            app.act(Action::Go(Page::NewTask), tx);
        }
    });
}
