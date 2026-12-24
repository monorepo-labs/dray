//! A row's menu, the same one from a right-click and from More, and a draft's.

use rune::{El, Tx, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::icons::lucide;
use ui_base::kit::{At, Entry, Item, Menu, grow};
use ui_base::rune::Icon;
use ui_base::store::Store;
use ui_base::store::order::Stage;
use ui_base::{Action, App, Page, faces, json, type_};

use crate::projects::server_of;
use crate::runs::{Run, items, runs, settled_shown};
use crate::{State, drafts, forget, marks, set_flags, state, write};

const FORK: &str = "Fork";

pub fn id(session: &str) -> String {
    format!("session/{session}")
}

pub fn draft_id(draft: &str) -> String {
    format!("draft/{draft}")
}

/// Opens a row's menu, never on a Delete already pressed once.
pub fn open(app: &mut App, id: String, at: At) {
    app.part_mut::<State>().armed = None;
    app.open_menu(id, at);
}

/// Draws whichever row's menu is open.
pub fn float(app: &App) {
    let Some(open) = app.menu.as_ref() else { return };
    let armed = state(app).armed.as_ref() == Some(&open.id);
    let (width, entries) = if let Some(id) = open.id.strip_prefix("session/") {
        let Some(item) = app.store.session(id) else { return };
        let targets = targets(&app.store, item);
        // Wider where one bot is named on its item, and fixed either way: the
        // frame must not resize as the question takes the items' place.
        let width = match &targets[..] {
            [(_, None)] => 224.0,
            [(_, Some(_))] => 256.0,
            _ => 160.0,
        };
        let entries = if armed {
            confirm(app, &open.id)
        } else {
            session(app, item, targets)
        };
        (width, entries)
    } else if open.id.starts_with("draft/") {
        let entries = if armed {
            confirm(app, &open.id)
        } else {
            vec![delete(&open.id)]
        };
        (160.0, entries)
    } else {
        return;
    };
    let menu = Menu::new(open.id.clone(), open.at.clone(), entries)
        .width(width)
        .ui_text()
        .submenus(open.sub.clone(), |app: &mut App, sub| {
            if let Some(open) = &mut app.menu {
                open.sub = sub;
            }
        });
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

fn item(name: &str, icon: &'static Icon, act: impl Fn(&mut App, &mut Tx) + 'static) -> Entry<App> {
    Item::new(name).icon(icon).icon_size(14.0).on_select(act).into()
}

/// Asks in place: the menu is already under the pointer, on a row that names the task.
fn delete(menu: &str) -> Entry<App> {
    let about = menu.to_string();
    let arm = move |app: &mut App, _: &mut Tx| app.part_mut::<State>().armed = Some(about.clone());
    let delete = Item::new("Delete").icon(&lucide::TRASH2).icon_size(14.0);
    delete.danger().keep_open().on_select(arm).into()
}

fn confirm(app: &App, menu: &str) -> Vec<Entry<App>> {
    let ink = app.look().c.muted_foreground;
    let question = text("Are you sure?").font(type_::UI).color(ink);
    let about = menu.to_string();
    let gone = move |app: &mut App, _: &mut Tx| match about.split_once('/') {
        Some(("draft", id)) => drafts::delete(app, id),
        Some((_, id)) => delete_session(app, id),
        None => {}
    };
    vec![
        Entry::Line(row().px(6.0).py(4.0).child(question)),
        Entry::Row(vec![
            Item::new("Cancel"),
            Item::new("Delete").danger().filled().on_select(gone),
        ]),
    ]
}

fn delete_session(app: &mut App, id: &str) {
    let gone = json!({ "sessionId": id });
    let about = id.to_string();
    app.call("delete_session", gone.clone(), move |app, reply, tx| match reply {
        Ok(_) => {
            app.store.event("session_deleted", &gone);
            forget(app, &about);
        }
        Err(e) => app.act(Action::Notice(ui_base::error_text(&e)), tx),
    });
}

/// What the row offers, worked out from where it is drawn and what it is doing.
fn session(app: &App, session: &SessionIndexItem, targets: Vec<Target>) -> Vec<Entry<App>> {
    let id = &session.session_id;
    let status = app.store.status(session);
    let place = place(app, session);
    let flags = |flags: ui_base::Value| {
        let id = id.clone();
        move |app: &mut App, _: &mut Tx| set_flags(app, &id, flags.clone(), |_, _| {})
    };
    let mut out: Vec<Entry<App>> = Vec::new();

    let forks = forks(session.harness).iter().enumerate().map(|(i, worktree)| {
        let (id, worktree) = (id.clone(), *worktree);
        let name = if worktree { "Fork in new worktree" } else { "Fork here" };
        let pick = Item::new(name).cap((i + 1).to_string());
        pick.on_select(move |app: &mut App, _: &mut Tx| fork(app, &id, worktree))
            .into()
    });
    out.push(
        // The copy is read off a transcript a running turn is still writing.
        Item::new(FORK)
            .icon(&lucide::GIT_BRANCH_PLUS)
            .disabled(status == SessionStatus::InProgress)
            .submenu(forks.collect())
            .into(),
    );
    if !session.archived && !place.inherits_pin {
        let (name, change) = match (session.pinned, session.aside) {
            (true, _) => ("Unpin", json!({ "pinned": false })),
            (_, true) => ("Pin", json!({ "pinned": true, "aside": false })),
            _ => ("Pin", json!({ "pinned": true })),
        };
        out.push(item(name, &lucide::PIN, flags(change)));
    }
    if !session.archived {
        out.push(match place.aside {
            true => item("Bring back", &lucide::ARCHIVE_RESTORE, flags(json!({ "aside": false }))),
            // Unpinned with it, or the row would stay up in Pinned.
            false => item(
                "Set aside",
                &lucide::ARCHIVE,
                flags(json!({ "aside": true, "pinned": false })),
            ),
        });
    }
    // A fork not yet carried out has run nothing there is to read.
    if status == SessionStatus::Idle && !session.archived && session.fork_from.is_none() {
        let id = id.clone();
        out.push(item("Mark unread", &lucide::CIRCLE, move |app, _| {
            app.store.mark_unread(&id);
            // Nothing to say where it fails: the mark is only the reader's own note.
            app.call(
                "mark_session_read",
                json!({ "sessionId": id, "read": false }),
                |_, _, _| {},
            );
        }));
    }
    if place.nested {
        let id = id.clone();
        out.push(item("Detach from parent", &lucide::UNLINK, move |app, _| {
            write(app, "detach_session", json!({ "sessionId": id }), |_, _| {});
        }));
    }
    out.extend(attach(app, id, targets));
    out.push(delete(&self::id(id)));
    out
}

/// What of a row's place in the list its menu turns on.
#[derive(Default)]
struct Placed {
    /// Its parent is in the list too, so there is a link to cut.
    nested: bool,
    aside: bool,
    /// Pinned through what it hangs under, with no pin of its own: pinning it would move nothing.
    inherits_pin: bool,
}

fn place(app: &App, session: &SessionIndexItem) -> Placed {
    let parent = session.parent_session_id.as_deref();
    let nested = parent.is_some_and(|p| items(app).iter().any(|i| i.session_id == p));
    let mut out = Placed {
        nested,
        aside: session.aside,
        inherits_pin: false,
    };
    if settled_shown(app) {
        return out;
    }
    let runs = runs(app, &marks::under(&app.store));
    for run in &runs {
        let Some(row) = run.rows().iter().find(|r| r.item.session_id == session.session_id) else {
            continue;
        };
        out.aside |= matches!(run, Run::Stage(Stage::Aside, _));
        out.inherits_pin = matches!(run, Run::Pinned(_)) && row.depth > 0 && !session.pinned;
    }
    out
}

/// Which forks an agent can make, as whether each is in a worktree of its own.
fn forks(harness: Harness) -> &'static [bool] {
    match harness {
        Harness::OpenCode | Harness::Acp(_) => &[false],
        _ => &[true, false],
    }
}

fn fork(app: &mut App, id: &str, worktree: bool) {
    // The app names a fork, as it names every session it makes.
    let fork = ui_base::new_id();
    let args = json!({ "sessionId": id, "forkId": fork, "worktree": worktree });
    app.call("fork_session", args, move |app, reply, tx| match reply {
        // From behind a page the copy is picked and the page stays, as in React.
        Ok(_) if !matches!(app.nav.page, Page::Task | Page::NewTask) => app.select(&fork),
        Ok(_) => app.act(Action::Open(fork), tx),
        Err(e) => app.act(Action::Notice(ui_base::error_text(&e)), tx),
    });
}

/// A digit picks a fork as soon as the submenu is drawn, wherever the focus is.
pub fn key(app: &mut App, tx: &mut Tx) -> bool {
    let Some(open) = app.menu.as_ref().filter(|m| m.sub.as_deref() == Some(FORK)) else {
        return false;
    };
    let Some(id) = open.id.strip_prefix("session/").map(String::from) else {
        return false;
    };
    let forks = app.store.session(&id).map_or(&[][..], |s| forks(s.harness));
    let digit = tx.key_base().and_then(|c| c.to_digit(10)).unwrap_or(0) as usize;
    let Some(worktree) = digit.checked_sub(1).and_then(|n| forks.get(n)) else {
        return false;
    };
    app.menu = None;
    fork(app, &id, *worktree);
    true
}

/// A bot a task can be handed to, and its machine where that is not the task's.
type Target<'a> = (&'a Bot, Option<&'a str>);

/// Every bot with a chat to hang it under, the task's own machine's first. None
/// for a settled task, nor for a bot's own chat.
fn targets<'a>(store: &'a Store, item: &SessionIndexItem) -> Vec<Target<'a>> {
    if item.archived || store.bot_at(&item.cwd).is_some() {
        return Vec::new();
    }
    let here = server_of(&item.cwd);
    let bots = store.bots.iter().filter(|b| store.bot_session(b).is_some());
    let mut out: Vec<Target> = bots
        .map(|bot| (bot, Some(server_of(&bot.path)).filter(|there| *there != here)))
        .collect();
    out.sort_by_key(|(_, there)| there.is_some());
    out
}

/// One bot is a pick already made, so it is named on the item itself.
fn attach(app: &App, id: &str, targets: Vec<Target>) -> Option<Entry<App>> {
    let act = |bot: &Bot| {
        let args = json!({ "sessionId": id, "bot": bot.id });
        move |app: &mut App, _: &mut Tx| write(app, "attach_session", args.clone(), |_, _| {})
    };
    match &targets[..] {
        [] => None,
        [(bot, there)] => {
            let words = text("Attach to").font(type_::UI).color(ink(app));
            let named = bot_name(app, bot, *there);
            let content = row()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .items_center()
                .child(words)
                .child(named);
            let item = Item::new(format!("Attach to {}", bot.name));
            Some(
                item.icon(&lucide::LINK2)
                    .icon_size(14.0)
                    .content(content)
                    .on_select(act(bot))
                    .into(),
            )
        }
        many => {
            let pick = |(bot, there): &Target| {
                let item = Item::new(bot.name.clone());
                // A submenu is as wide as its rows: 256px less its own padding.
                let named = bot_name(app, bot, *there).max_w(236.0);
                item.content(named).on_select(act(bot)).into()
            };
            let item = Item::new("Attach to bot").icon(&lucide::LINK2);
            Some(item.submenu(many.iter().map(pick).collect()).into())
        }
    }
}

fn ink(app: &App) -> rune::Color {
    app.look().var("--popover-foreground")
}

fn bot_name(app: &App, bot: &Bot, there: Option<&str>) -> El {
    let look = app.look();
    let avatar = bot.avatar.as_ref().map_or_else(
        || faces::Avatar::seeded(&bot.id),
        |a| faces::Avatar {
            shape: a.shape.clone(),
            hue: a.hue as f32,
            colour: a.colour.clone(),
        },
    );
    let name = text(bot.name.clone()).font(type_::UI).color(ink(app)).truncate();
    let machine = there.map(|id| {
        let name = app.store.machines.get(id).map_or(id, |m| m.name.as_str());
        text(name).font(type_::UI).color(look.c.muted_foreground).ml(8.0)
    });
    row()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .child(faces::bot_face(look, &avatar, 16.0, faces::Mood::Idle))
        .child(row().shrink().min_w(0.0).child(name))
        .child(grow())
        .children(machine)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::store::fixture::session_json;

    fn store(rows: ui_base::Value, bots: ui_base::Value) -> Store {
        let mut store = Store::default();
        store.land_sessions(rows);
        store.land_bots(bots);
        store
    }

    fn row(id: &str, cwd: &str) -> ui_base::Value {
        session_json(id, id, "2026-01-01T00:00:00Z", json!({ "cwd": cwd }))
    }

    fn bot(id: &str, path: &str) -> ui_base::Value {
        json!({ "id": id, "name": id, "path": path, "created": "2026-01-01T00:00:00Z" })
    }

    #[test]
    fn a_task_goes_to_any_bot_with_a_chat_its_own_machines_first() {
        let store = store(
            json!([
                row("task", "/repo"),
                row("far-chat", "dray://box/bots/far"),
                row("near-chat", "/bots/near")
            ]),
            json!([
                bot("far", "dray://box/bots/far"),
                bot("silent", "/bots/silent"),
                bot("near", "/bots/near")
            ]),
        );
        let to = |id: &str| -> Vec<(String, Option<String>)> {
            let item = store.session(id).unwrap();
            let found = targets(&store, item).into_iter();
            found.map(|(b, there)| (b.id.clone(), there.map(Into::into))).collect()
        };
        assert_eq!(to("task"), [("near".into(), None), ("far".into(), Some("box".into()))]);
        assert!(to("near-chat").is_empty());
    }

    #[test]
    fn a_settled_task_goes_to_no_bot() {
        let mut settled = row("task", "/repo");
        settled["archived"] = json!(true);
        let store = store(json!([settled, row("chat", "/bots/a")]), json!([bot("a", "/bots/a")]));
        assert!(targets(&store, store.session("task").unwrap()).is_empty());
    }

    #[test]
    fn agents_that_cannot_fork_into_a_worktree_are_not_offered_one() {
        assert_eq!(forks(Harness::ClaudeCode), [true, false]);
        assert_eq!(forks(Harness::OpenCode), [false]);
        assert_eq!(forks(Harness::Acp("goose")), [false]);
    }
}
