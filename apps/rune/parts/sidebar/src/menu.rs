//! A session row's menu, the same one from a right-click and from More.

use rune::Tx;
use ui_base::dray_core::store::SessionStatus;
use ui_base::icons::lucide;
use ui_base::kit::{At, Entry, Item, Menu};
use ui_base::{App, json};

use crate::{State, state};

pub fn id(session: &str) -> String {
    format!("session/{session}")
}

pub fn open(app: &mut App, session: &str, at: At) {
    app.part_mut::<State>().armed = None;
    app.open_menu(id(session), at);
}

fn flag(session: &str, name: &'static str, on: bool) -> impl Fn(&mut App, &mut Tx) + 'static {
    let session = session.to_string();
    move |app, _| app.send("set_session_flags", json!({ "sessionId": session, name: on }))
}

/// Draws whichever row's menu is open.
pub fn float(app: &App) {
    let Some(open) = app.menu.as_ref() else { return };
    let Some(session) = open.id.strip_prefix("session/").and_then(|id| app.store.session(id)) else {
        return;
    };
    let id = session.session_id.clone();
    let mut entries: Vec<Entry<App>> = Vec::new();
    if state(app).armed.as_ref() == Some(&id) {
        entries.push(Entry::Label("Are you sure?".into()));
        entries.push(Item::new("Cancel").into());
        let gone = id.clone();
        let delete = Item::new("Delete")
            .danger()
            .on_select(move |app: &mut App, _: &mut Tx| {
                app.send("delete_session", json!({ "sessionId": gone }));
            });
        entries.push(delete.into());
    } else {
        let status = app.store.status(session);
        let fork = |worktree: bool| {
            let id = id.clone();
            move |app: &mut App, _: &mut Tx| {
                // The app names a fork, as it names every session it makes.
                let fork = ui_base::new_id();
                let args = json!({ "sessionId": id, "forkId": fork, "worktree": worktree });
                app.call("fork_session", args, move |app, reply, tx| match reply {
                    Ok(_) => app.act(ui_base::Action::Open(fork), tx),
                    Err(e) => app.act(ui_base::Action::Notice(ui_base::error_text(&e)), tx),
                });
            }
        };
        entries.push(
            Item::new("Fork")
                .icon(&lucide::GIT_BRANCH)
                .disabled(status == SessionStatus::InProgress)
                .submenu(vec![
                    Item::new("Fork in new worktree").hint("1").on_select(fork(true)).into(),
                    Item::new("Fork here").hint("2").on_select(fork(false)).into(),
                ])
                .into(),
        );
        if !session.archived {
            let (name, icon) = if session.pinned {
                ("Unpin", &lucide::PIN_OFF)
            } else {
                ("Pin", &lucide::PIN)
            };
            entries.push(
                Item::new(name)
                    .icon(icon)
                    .on_select(flag(&id, "pinned", !session.pinned))
                    .into(),
            );
            let (name, icon) = if session.aside {
                ("Bring back", &lucide::ARROW_UP)
            } else {
                ("Set aside", &lucide::ARROW_DOWN)
            };
            entries.push(
                Item::new(name)
                    .icon(icon)
                    .on_select(flag(&id, "aside", !session.aside))
                    .into(),
            );
            if status == SessionStatus::Idle && session.fork_from.is_none() {
                let unread = id.clone();
                let mark = Item::new("Mark unread")
                    .icon(&lucide::MAIL)
                    .on_select(move |app: &mut App, _: &mut Tx| {
                        app.send("mark_session_read", json!({ "sessionId": unread, "read": false }));
                    });
                entries.push(mark.into());
            }
        }
        // A dot has no room for the button a full row draws. Never mid-turn.
        if app.rail() && (session.archived || status != SessionStatus::InProgress) {
            let (name, icon) = if session.archived {
                ("Unsettle", &lucide::UNDO2)
            } else {
                ("Settle", &lucide::CHECK)
            };
            let settle = Item::new(name).icon(icon);
            entries.push(settle.on_select(flag(&id, "archived", !session.archived)).into());
        }
        if session
            .parent_session_id
            .as_deref()
            .is_some_and(|p| app.store.session(p).is_some())
        {
            let child = id.clone();
            let detach = Item::new("Detach from parent").icon(&lucide::UNLINK);
            entries.push(
                detach
                    .on_select(move |app: &mut App, _: &mut Tx| {
                        app.send("detach_session", json!({ "sessionId": child }));
                    })
                    .into(),
            );
        }
        entries.push(Entry::Separator);
        let arm = Item::new("Delete").icon(&lucide::TRASH2).danger().keep_open();
        entries.push(
            arm.on_select(move |app: &mut App, _: &mut Tx| app.part_mut::<State>().armed = Some(id.clone()))
                .into(),
        );
    }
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
