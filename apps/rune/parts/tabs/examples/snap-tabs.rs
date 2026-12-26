//! `./snap tabs`

#[path = "../fixtures/holder.rs"]
mod holder;

use holder::{Holder, Kept};
use part_tabs::{Pick, PickKind, Rename, Rows};
use rune::{El, Side, col, el, row};
use ui_base::kit::{At, shadows};
use ui_base::{Action, App, Chromium, Engine, Page, Place, View, fixture, snapshot};

/// The strip as the shell sets it: the sidebar's column to its left and the
/// sheet under it, so the first tab's join to the sheet shows.
fn framed(app: &App) -> El {
    let look = app.look();
    let left = app.sidebar_width().map_or(48.0, |_| 80.0);
    let edge = if app.sidebar_width().is_some() { 80.0 } else { 8.0 };
    let r = app.sheet_corner();
    let sheet = shadows(el(), look.shadow("--shadow-sheet"))
        .corners([r, 8.0, 8.0, 8.0])
        .fill(look.sheet())
        .clip_soft(0.0)
        .grow(1.0)
        .h_full();
    let below = match app.nav.view {
        View::Pick => sheet.children(app.draw(Place::View(View::Pick, ""))),
        _ => sheet,
    };
    col()
        .w_full()
        .h_full()
        .fill(look.frame())
        .child(
            row()
                .h(36.0)
                .w_full()
                // Over the sheet, whose ring the lit tab covers.
                .paint_order(1)
                .child(el().w(left).h_full())
                .child(row().h_full().grow(1.0).min_w(0.0).children(app.draw(Place::Titlebar))),
        )
        .child(
            row()
                .grow(1.0)
                .w_full()
                .child(el().w(edge))
                .child(below)
                .child(el().w(8.0))
                .pb(8.0),
        )
}

fn setup(app: &mut App, session: &str) {
    app.use_parts(&[&part_tabs::Tabs, &Holder]);
    fixture::world(app);
    app.nav.page = Page::Task;
    app.nav.session = Some(session.into());
    app.stage((940.0, 84.0), framed);
}

fn mixed(app: &mut App) {
    setup(app, "idle");
    app.part_mut::<Rows>().remember("idle", |m| m.changes = true);
    holder::fill(app, "idle");
    holder::terminal(app, "idle");
}

fn plus(app: &mut App, sub: Option<&str>) {
    app.part_mut::<Engine>().chromium = Some(Chromium::Absent);
    app.stage((1200.0, 260.0), framed);
    app.open_menu("tabs/plus", At::Key("tabs/plus".into(), Side::Bottom));
    if let Some(open) = &mut app.menu {
        open.sub = sub.map(Into::into);
    }
}

/// Its chat, two tasks, a Diff on a task and Files on its own folder.
fn bot(app: &mut App) {
    setup(app, "bot-chat");
    app.store.land_sessions(holder::bot_sessions());
    let tx = &mut Default::default();
    for id in ["task-a", "task-b"] {
        app.act(
            Action::OpenTask {
                id: id.into(),
                alone: false,
            },
            tx,
        );
        app.act(Action::Open("bot-chat".into()), tx);
    }
    let pick = |id: &str, kind, target: &str| Pick {
        id: id.into(),
        kind,
        target: target.into(),
    };
    let picks = vec![
        pick("diff", PickKind::Changes, "task-a"),
        pick("files", PickKind::Files, "bot"),
    ];
    app.part_mut::<Rows>().picks.insert("bot".into(), picks);
}

/// The row `./scratch react` shows once each view is opened from +.
fn beside(app: &mut App, view: View) {
    setup(app, "login");
    app.store.land_sessions(holder::seeded_sessions());
    holder::terminal(app, "login");
    app.part_mut::<Kept>().add("login", "blank:0", "New tab");
    app.part_mut::<Rows>().remember("login", |m| {
        (m.changes, m.files) = (true, true);
        m.order = ["chat", "changes", "terminal", "blank:0", "files"]
            .map(String::from)
            .to_vec();
    });
    app.nav.view = view;
}

/// Files on a task whose worktree went.
fn gone(app: &mut App) {
    bot(app);
    app.stage((940.0, 320.0), framed);
    let rows = app.part_mut::<Rows>();
    rows.picks.get_mut("bot").expect("two picks")[1].target = "task-gone".into();
    rows.pick_lit.insert("bot".into(), "files".into());
    app.nav.view = View::Pick;
}

fn main() {
    snapshot::run(&[
        ("strip-lone", |app| setup(app, "idle")),
        ("strip-two", |app| {
            setup(app, "idle");
            app.part_mut::<Rows>().remember("idle", |m| m.changes = true);
        }),
        ("strip-mixed", mixed),
        ("strip-lit-diff", |app| {
            mixed(app);
            app.nav.view = View::Changes;
        }),
        ("strip-page", |app| {
            mixed(app);
            app.nav.view = View::Browser;
        }),
        ("strip-terminal", |app| {
            mixed(app);
            app.nav.view = View::Terminal;
        }),
        ("strip-crowded", |app| {
            mixed(app);
            for i in 0..20 {
                app.store.files.open("idle", &format!("/a/part_{i}.rs"), None);
            }
        }),
        ("strip-shut", |app| {
            mixed(app);
            app.prefs.set("ade.sidebarCollapsed", true);
        }),
        ("strip-working", |app| {
            setup(app, "working");
            holder::fill(app, "working");
            holder::terminal(app, "working");
            app.nav.view = View::Files;
        }),
        ("strip-remote", |app| {
            mixed(app);
            app.store.land_sessions(holder::far_sessions());
            holder::machines(app);
        }),
        ("strip-filtered", |app| {
            mixed(app);
            app.prefs.set("ade.projectFilter", fixture::DRAY);
        }),
        ("plus-menu", |app| {
            setup(app, "idle");
            plus(app, None);
        }),
        ("plus-menu-no-engine", |app| {
            setup(app, "idle");
            plus(app, None);
            app.part_mut::<Engine>().chromium = None;
        }),
        ("plus-menu-machines", |app| {
            mixed(app);
            holder::machines(app);
            plus(app, Some("Terminal"));
        }),
        ("rename", |app| {
            mixed(app);
            let edit = rune::TextEdit::new("Why does the sidebar jump");
            app.part_mut::<Rows>().rename = Some(Rename {
                row: "idle".into(),
                edit,
            });
        }),
        ("tab-menu", |app| {
            mixed(app);
            app.stage((940.0, 120.0), framed);
            app.open_menu("tabs/menu/page:1", At::Point(400.0, 24.0));
        }),
        ("beside-chat", |app| beside(app, View::Chat)),
        ("beside-files", |app| beside(app, View::Files)),
        ("bot", bot),
        ("bot-task", |app| {
            bot(app);
            app.act(
                Action::OpenTask {
                    id: "task-b".into(),
                    alone: false,
                },
                &mut Default::default(),
            );
        }),
        ("bot-plus", |app| {
            bot(app);
            plus(app, Some("Terminal"));
        }),
        ("pick-gone", gone),
        ("pick-menu", |app| {
            gone(app);
            app.open_menu("tabs/target/files", At::Key("tabs/target/files".into(), Side::Bottom));
        }),
        ("hidden", |app| {
            setup(app, "review");
            app.store.land_sessions(holder::hidden_sessions());
        }),
        ("new-task", |app| {
            setup(app, "idle");
            app.nav.page = Page::NewTask;
            holder::fill(app, "new-task");
            holder::terminal(app, "new-task");
            app.store.terminals.unlight("new-task");
        }),
        ("new-task-plus", |app| {
            setup(app, "idle");
            app.nav.page = Page::NewTask;
            holder::machines(app);
            plus(app, Some("Terminal"));
        }),
    ]);
}
