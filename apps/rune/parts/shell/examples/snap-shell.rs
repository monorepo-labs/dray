//! `./snap shell`. The other places are stand-ins: a part draws only itself.

use rune::{El, col, el, row, text};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::kit::frame::{Sheet, lit_tab};
use ui_base::{App, Page, PanelTab, Part, Place, View, fixture, json, snapshot, stand_in, type_};

struct Rest;

const TREE: &str = "/home/me/proj/.claude/worktrees/ivory-plum-glacier-with-a-very-long-name";

impl Part for Rest {
    fn id(&self) -> &'static str {
        "rest"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let name = match place {
            Place::Titlebar => return Some(tabs(app)),
            Place::SplitCards("idle", false, 0) if app.prefs.bool("snap.split") == Some(true) => {
                let card = Sheet::new(stand_in(app.look(), "A split card")).build(app.look());
                return Some(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(el().w(6.0).fill(app.look().frame_scrim()))
                        .child(card.grow(1.0)),
                );
            }
            Place::Page(Page::NewTask) => {
                let box_ = col().w(640.0).h(120.0).radius(14.0).fill(app.look().c.composer);
                return Some(col().w_full().items_center().child(box_));
            }
            Place::Welcome if app.prefs.bool("snap.welcome") == Some(true) => "The welcome",
            Place::Composer(None) => {
                return Some(el().w_full().h(120.0).child(stand_in(app.look(), "The composer")));
            }
            Place::Sidebar => "The sidebar",
            Place::Page(_) | Place::View(..) => "The main column",
            Place::RightPanel(_) => "The panel",
            _ => return None,
        };
        Some(stand_in(app.look(), name))
    }

    fn sheet_corner(&self, app: &App) -> Option<f32> {
        flush(app).then_some(0.0)
    }
}

fn hidden(app: &App) -> bool {
    app.store.session("idle").is_some_and(|i| i.hidden)
}

/// Whether the first tab stands on the sheet's edge.
fn flush(app: &App) -> bool {
    let row = matches!(app.nav.main(), Page::Task | Page::NewTask) && app.prefs.bool("snap.welcome") != Some(true);
    row && !hidden(app) && app.sidebar_width().is_some_and(|w| w >= 48.0)
}

/// A first tab where the real row draws it, and a branch button at the far end.
fn tabs(app: &App) -> El {
    let look = app.look();
    if !matches!(app.nav.main(), Page::Task | Page::NewTask) || app.prefs.bool("snap.welcome") == Some(true) {
        return el();
    }
    let flush = flush(app);
    let long = app.store.session("idle").is_some_and(|i| i.cwd == TREE);
    // Over the sidebar, as the real row has it.
    let crumb = hidden(app).then(|| {
        let back = 48.0 - app.sidebar_width().unwrap_or(0.0).max(48.0);
        let parent = text("Ship the exports /").font(type_::UI);
        parent.color(look.c.muted_foreground).ml(back).pr(8.0)
    });
    row()
        .w_full()
        .h_full()
        .items_center()
        .children(crumb)
        .child(
            row()
                .h(34.0)
                .w(176.0)
                .mt(2.0)
                .ml(-1.0)
                .px(12.0)
                .items_center()
                .child(lit_tab(look, [if flush { 0.0 } else { 10.0 }, 10.0], None))
                .child(text("dray / Fix it").font(type_::UI).color(look.c.foreground)),
        )
        .child(el().grow(1.0))
        .child(
            row()
                .min_w(0.0)
                .w(if long { 170.0 } else { 120.0 })
                .justify_end()
                .children(app.draw(Place::Branch("idle"))),
        )
}

fn setup(app: &mut App) {
    app.use_parts(&[&part_shell::Shell, &Rest]);
    fixture::world(app);
    app.stage((1200.0, 800.0), |app| app.draw(Place::Frame).unwrap_or_else(rune::el));
}

fn task(app: &mut App) {
    setup(app);
    // Not `null`, which is a session that is gone.
    app.answer_with(&["get_session_by_id"], |_, _| Err(json!("offline")));
    app.answers(&[("mark_session_read", json!(null))]);
    app.open("idle");
}

fn edit(app: &mut App, change: impl FnOnce(&mut SessionIndexItem)) {
    let idle = app.store.sessions.iter_mut().find(|i| i.session_id == "idle");
    change(idle.expect("in the fixture"));
}

fn shut(app: &mut App) {
    app.prefs.set("ade.sidebarCollapsed", true);
}

fn main() {
    snapshot::run(&[
        ("frame-default", |app| {
            task(app);
            app.nav.panel = Some(PanelTab::Tasks);
            app.prefs.set("ade.rightPanelWidth.idle", 400);
        }),
        ("frame-collapsed", |app| {
            task(app);
            shut(app);
        }),
        ("frame-rail", |app| {
            task(app);
            app.prefs.set("ade.sidebarWidth", 56);
        }),
        ("page", |app| {
            setup(app);
            app.nav.page = Page::Issues;
        }),
        ("page-collapsed", |app| {
            setup(app);
            shut(app);
            app.nav.page = Page::Issues;
        }),
        ("centered-new-task", setup),
        ("bot-welcome", |app| {
            setup(app);
            app.prefs.set("snap.welcome", true);
        }),
        ("hidden-session", |app| {
            task(app);
            let parent = Some("done".to_string());
            edit(app, |i| (i.hidden, i.parent_session_id) = (true, parent));
        }),
        ("panel-left-split", |app| {
            task(app);
            app.nav.panel = Some(PanelTab::Tasks);
            app.prefs.set("ade.panelSide", "left");
            app.prefs.set("ade.rightPanelWidth.idle", 320);
            app.prefs.set("snap.split", true);
            app.panes.chat_floor = 0.0;
        }),
        ("branch-button", |app| {
            task(app);
            edit(app, |i| {
                i.cwd = TREE.into();
                i.branch = Some("worktree-ivory-plum-glacier-with-a-very-long-name".into());
            });
        }),
        ("files", |app| {
            task(app);
            app.nav.view = View::Files;
        }),
    ]);
}
