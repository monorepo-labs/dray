//! `PullDetail.tsx`: the picked pull request, every task it has had, and under
//! them the box that starts another on its own branch.

use rune::{ColorSpan, Cursor, El, Side, col, el, icon, row, text};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::icons::lucide;
use ui_base::kit::{At, Entry, Item, Menu, grow};
use ui_base::theme::Theme;
use ui_base::{Action, App, Place, PullBody, faces, fade, radius, stand_in, type_};

use crate::inbox::{Checkout, InboxRow, unresolved_keys};
use crate::lists::{FIGURES, task_name};
use crate::page::refresh_button;
use crate::reads::{self, picked_pull, pull_read};
use crate::{data, start, state};

const EARLIER: &str = "pulls/earlier";

/// The pane, while something is picked.
pub fn pane(app: &App) -> Option<El> {
    let row_ = data::listing(app).picked?;
    let look = app.look();
    let loading = pull_read(app, &row_).is_some_and(|r| r.loading);
    let heading = text("Details").font(type_::medium(type_::UI)).color(look.c.foreground);
    let strip = row()
        .w_full()
        .h(34.0)
        .px(8.0)
        .pt(6.0)
        .items_center()
        .child(row().px(8.0).py(4.0).child(heading))
        .child(grow())
        .child(
            refresh_button(app, "pulls/pane-refresh", 12.0, loading).on_press(|app: &mut App| reads::pull(app, true)),
        );

    let pr = picked_pull(app, &row_);
    let unresolved = pr.map(|pr| unresolved_keys(&pr.comments)).unwrap_or_default();
    let body = PullBody {
        cwd: &row_.key,
        branch: &row_.mark.head_ref_name,
        number: row_.mark.number,
        picked: &state(app).pane.ticked,
        unresolved: &unresolved,
    };
    let body = app.draw(Place::PullBody(&body));
    let body = body.unwrap_or_else(|| stand_in(look, "The pull request"));
    Some(
        col()
            .key(format!("pulls/pane/{}", row_.mark.url))
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(strip)
            .children(tasks(app, &row_))
            .child(col().w_full().grow(1.0).min_h(0.0).child(body))
            .children(pr.map(|_| foot(app, &row_))),
    )
}

/// The latest task by name, and the ones before it behind a count.
fn tasks(app: &App, row_: &InboxRow) -> Option<El> {
    let look = app.look();
    let all = data::sessions_for(app, row_);
    let (latest, earlier) = all.split_first()?;
    let line = row()
        .w_full()
        .gap(6.0)
        .px(12.0)
        .py(8.0)
        .items_center()
        .child(text("Task").font(type_::UI).color(look.c.muted_foreground))
        .child(session_link(app, latest))
        .children((!earlier.is_empty()).then(|| earlier_tasks(app, earlier)));
    let edge = el().h(1.0).w_full().fill(look.c.border);
    Some(col().w_full().child(line).child(edge))
}

/// A small text button's hover and corners.
fn link(look: &Theme, key: &str) -> El {
    row()
        .key(key)
        .role("button")
        .px(4.0)
        .py(2.0)
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Pointer)
        .hover_fill(look.var("--sidebar-accent"))
        .focus_ring(2.0, 0.0, look.var("--sidebar-ring"))
}

fn session_link(app: &App, item: &SessionIndexItem) -> El {
    let look = app.look();
    let c = &look.c;
    let bot = data::bot_of(app, item);
    let ink = if item.archived {
        c.muted_foreground
    } else {
        c.foreground
    };
    let name = task_name(bot, item);
    let help = bot.map_or_else(|| "Open task".to_string(), |b| format!("Open {}'s task", b.name));
    let settled = || {
        text("· Settled")
            .font(type_::UI)
            .color(fade(c.muted_foreground, 0.7))
            .shrink_by(0.0)
    };
    let id = item.session_id.clone();
    link(look, "pulls/task")
        .label(name.clone())
        .min_w(0.0)
        .gap(4.0)
        .children(bot.map(|b| faces::bot_face(look, &faces::Avatar::of(b), 14.0, faces::Mood::Idle)))
        .child(text(name).font(type_::UI).color(ink).truncate().min_w(0.0))
        .children(item.archived.then(settled))
        .child(icon(&lucide::CHEVRON_RIGHT, 12.0).color(fade(ink, 0.6)))
        .help(help)
        .on_press(move |app: &mut App, tx: &mut rune::Tx| app.act(Action::Open(id.clone()), tx))
}

fn earlier_tasks(app: &App, tasks: &[&SessionIndexItem]) -> El {
    let look = app.look();
    let ink = look.c.muted_foreground;
    let open = app.menu(EARLIER).cloned();
    if let Some(open) = &open {
        let entries = tasks.iter().map(|task| {
            let bot = data::bot_of(app, task);
            let id = task.session_id.clone();
            let mut item = Item::new(task_name(bot, task)).truncate();
            if let Some(bot) = bot {
                item = item.lead(faces::bot_face(look, &faces::Avatar::of(bot), 16.0, faces::Mood::Idle));
            }
            if task.archived {
                item = item.note("Settled");
            }
            Entry::from(item.on_select(move |app: &mut App, tx| app.act(Action::Open(id.clone()), tx)))
        });
        let menu = Menu::new(EARLIER, open.at.clone(), entries.collect()).width(288.0);
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let words = format!("{} earlier", tasks.len());
    link(look, "pulls/earlier-trigger")
        .label(words.clone())
        .expanded(open.is_some())
        .shrink_by(0.0)
        .gap(2.0)
        .child(text(words).font(type_::UI).color(ink))
        .child(icon(&lucide::CHEVRON_DOWN, 12.0).color(fade(ink, 0.6)))
        .on_press(|app: &mut App| {
            app.open_menu(EARLIER, At::Key("pulls/earlier-trigger".into(), Side::Bottom));
        })
}

/// Where a task will run, the box that starts one, and what it is waiting on.
fn foot(app: &App, row_: &InboxRow) -> El {
    let c = &app.look().c;
    let pane = &state(app).pane;
    let writable = !row_.listing.is_cross_repository;
    let note = |words: String| text(words).font(type_::UI).color(c.muted_foreground);
    let padded = |e: El| row().w_full().px(12.0).child(e.min_w(0.0));

    let place = if writable {
        let lead = "New worktree on ";
        let branch = &row_.mark.head_ref_name;
        let lit = ColorSpan::new(lead.len() as u32, (lead.len() + branch.len()) as u32, c.foreground);
        let words = note(format!("{lead}{branch}, the PR's own branch")).truncate();
        row()
            .w_full()
            .gap(6.0)
            .items_center()
            .child(icon(&lucide::GIT_BRANCH, 14.0).color(c.muted_foreground))
            .child(words.spans(vec![lit.to_span()]).min_w(0.0))
    } else {
        let words = "Read only. This branch lives in a fork, so an agent here can't push to it.";
        note(words.into()).wrap()
    };
    let cloning = pane.cloning.as_ref().filter(|_| writable).map(|(_, said)| {
        let parts: Vec<&str> = row_.repo.rsplitn(3, '/').take(2).collect();
        let name = parts.into_iter().rev().collect::<Vec<_>>().join("/");
        let words = if said.is_empty() {
            format!("Cloning {name}…")
        } else {
            format!("Cloning {name} · {said}")
        };
        padded(note(words).font(FIGURES).truncate())
    });
    let attaches = match data::checkout(app, row_) {
        Checkout::Attach(path) if writable => Some(padded(
            note(format!(
                "Attaches {path} first, the checkout a task of this repo already uses."
            ))
            .wrap(),
        )),
        _ => None,
    };
    let error = pane
        .error
        .as_ref()
        .map(|e| padded(text(e.clone()).font(type_::UI).color(c.destructive).wrap()));
    col()
        .w_full()
        .gap(8.0)
        .px(12.0)
        .pt(8.0)
        .pb(12.0)
        .child(padded(place).min_h(24.0).items_center())
        .children(writable.then(|| start::start_box(app, row_)))
        .children(cloning)
        .children(attaches)
        .children(error)
}
