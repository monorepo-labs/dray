//! The task list and what sits over it: search and the settled toggle.

use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, grow, kbd};
use ui_base::store::Read;
use ui_base::store::order::{Group, Live, live_groups, settled_groups};
use ui_base::{Action, App, fade, type_};

use crate::{State, row::row_key, row::session, state};

/// Rows the settled list draws at first. The rest is `sidebar`'s to page.
const SETTLED: usize = 200;

pub fn header(app: &App) -> El {
    let look = app.look();
    let settled = state(app).settled;
    let tool = |key: &str, name: &str, icon| {
        Button::new(key)
            .name(name)
            .icon(icon)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .muted()
            .build(look)
            .help(name)
    };
    let search = tool("list/search", "Search", &lucide::SEARCH).on_press(|app: &mut App, tx: &mut Tx| {
        if state(app).search.is_some() {
            close_search(app)
        } else {
            open_search(app, tx)
        }
    });
    let (name, glyph) = if settled {
        ("Show active", &lucide::UNDO2)
    } else {
        ("Show settled", &lucide::CHECK_CHECK)
    };
    let toggle = tool("list/settled", name, glyph).on_press(|app: &mut App| {
        let settled = !state(app).settled;
        app.part_mut::<State>().settled = settled;
        if settled && app.store.settled.is_none() {
            app.read(Read::Settled);
        }
    });
    let label = text("All Projects").font(type_::UI).color(look.c.muted_foreground);
    row()
        .pt(20.0)
        .pb(4.0)
        .pl(16.0)
        .pr(8.0)
        .gap(2.0)
        .items_start()
        .child(label)
        .child(grow())
        .child(search)
        .child(toggle)
}

pub fn open_search(app: &mut App, tx: &mut Tx) {
    app.part_mut::<State>().search.get_or_insert_with(|| TextEdit::new(""));
    tx.focus_when_shown("list/query", false);
}

fn close_search(app: &mut App) {
    app.part_mut::<State>().search = None;
}

pub fn search(app: &App) -> Option<El> {
    let look = app.look();
    let edit = state(app).search.as_ref()?;
    let field = text_input(edit, type_::UI)
        .key("list/query")
        .single_line()
        .grow(1.0)
        .color(look.c.foreground)
        .placeholder("Search", look.c.muted_foreground)
        .label("Search tasks")
        .no_focus_ring()
        .on_edit(|app: &mut App| app.part_mut::<State>().search.get_or_insert_with(|| TextEdit::new("")))
        .on_escape(|app: &mut App, _| close_search(app));
    let esc = (!edit.text.is_empty()).then(|| kbd(look, "Esc"));
    Some(
        col()
            .px(8.0)
            .child(row().h(28.0).px(6.0).gap(4.0).items_center().child(field).children(esc)),
    )
}

/// The runs now on screen, in the order they are drawn.
fn groups(app: &App) -> Vec<Group<'_>> {
    let state = state(app);
    let query = state
        .search
        .as_ref()
        .map(|e| e.text.trim().to_lowercase())
        .unwrap_or_default();
    let matches = |title: &str| query.is_empty() || title.to_lowercase().contains(&query);
    if state.settled {
        let items: Vec<_> = app
            .store
            .settled
            .iter()
            .flatten()
            .filter(|i| matches(&i.title))
            .take(SETTLED)
            .collect();
        return settled_groups(&items, &app.store.projects);
    }
    let mut items = app.store.listed_sessions();
    items.retain(|i| matches(&i.title));
    let live = Live {
        status: &|i| app.store.status(i),
        asking: &|id| app.store.asking(id),
        // The pull requests part's to answer, once it holds the marks.
        mark: &|_| None,
        now: app.now,
    };
    live_groups(&items, &live)
}

pub fn list(app: &App) -> El {
    let look = app.look();
    let settled = state(app).settled;
    let groups = groups(app);
    let mut list = col()
        .key(if settled { "settled" } else { "live" })
        .scroll(ScrollSpec::default())
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .px(8.0)
        .pb(12.0)
        .gap(1.0);
    if groups.is_empty() {
        let query = state(app)
            .search
            .as_ref()
            .map(|e| e.text.trim().to_string())
            .filter(|q| !q.is_empty());
        let note = match (query, settled) {
            (Some(q), _) => format!("No tasks matching \"{q}\"."),
            (None, true) if app.store.settled.is_none() => return list,
            (None, true) => "Nothing settled yet.".into(),
            (None, false) if !app.store.listed => return list,
            (None, false) => "No tasks yet.".into(),
        };
        return list.child(col().px(8.0).py(24.0).child(ui_base::kit::empty(look, note)));
    }
    for (i, group) in groups.iter().enumerate() {
        if i > 0 {
            list = list.child(el().h(16.0));
        }
        let heading = match group {
            Group::Pinned(_) => Some("Pinned".to_string()),
            Group::Project(path, _) => Some(project_name(app, path)),
            Group::Stage(..) => None,
        };
        let heading = heading.map(|name| {
            let name = text(name)
                .font(type_::UI)
                .color(fade(look.c.muted_foreground, 0.7))
                .truncate();
            row().h(28.0).items_end().pb(4.0).pl(8.0).child(name)
        });
        list = list
            .children(heading)
            .children(group.rows().iter().map(|r| session(app, r, settled)));
    }
    list
}

fn project_name(app: &App, path: &str) -> String {
    let known = app
        .store
        .projects
        .iter()
        .find(|p| p.path == path)
        .map(|p| p.name.clone());
    known.unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path).to_string())
}

/// Selects the row `step` away from the selected one, or the first.
pub fn walk(app: &mut App, step: isize, tx: &mut Tx) {
    let ids: Vec<String> = groups(app)
        .iter()
        .flat_map(|g| g.rows())
        .map(|r| r.item.session_id.clone())
        .collect();
    let at = ids.iter().position(|id| app.nav.session.as_ref() == Some(id));
    let next = match at {
        Some(at) => at.checked_add_signed(step),
        None => Some(0),
    };
    if let Some(id) = next.and_then(|n| ids.get(n)) {
        tx.scroll_into_view(row_key(id));
        app.act(Action::Open(id.clone()), tx);
    }
}
