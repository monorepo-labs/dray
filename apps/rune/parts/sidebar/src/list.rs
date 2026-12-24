//! The task list and what sits over it: search and the settled toggle.

use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, kbd};
use ui_base::store::Read;
use ui_base::store::order::{Group, Live, live_groups, settled_groups};
use ui_base::{Action, App, fade, type_};

use crate::scope::Scope;
use crate::{State, filter, row::row_key, row::session, state};

/// Rows the settled list draws at first. The rest is `sidebar`'s to page.
const SETTLED: usize = 200;

/// The width of the buttons at the header's end.
pub const TOOLS: f32 = 50.0;

/// The project filter and the list's buttons.
pub fn header(app: &App) -> Option<El> {
    let look = app.look();
    let scope = Scope::of(app);
    if !filter::shown(app, &scope) {
        return None;
    }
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
    let search = tool("list/search", "Search", &lucide::SEARCH);
    // Keeps the field's focus, or its blur would close an empty search and this
    // press would open it straight back up.
    let search = search
        .preserve_focus_on_press(true)
        .on_press(|app: &mut App, tx: &mut Tx| {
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
    let tools = row().w(TOOLS).pt(4.0).gap(2.0).child(search).child(toggle);
    let row = row().pt(16.0).pl(12.0).pr(8.0).items_start();
    Some(row.child(filter::band(app, &scope)).child(tools))
}

pub fn open_search(app: &mut App, tx: &mut Tx) {
    // The rail has no field, so a search opens it out for as long as it is up.
    app.unfolded = true;
    app.part_mut::<State>().search.get_or_insert_with(|| TextEdit::new(""));
    tx.focus_when_shown("list/query", false);
}

fn close_search(app: &mut App) {
    app.unfolded = false;
    let state = app.part_mut::<State>();
    (state.search, state.fold) = (None, false);
}

/// The field took the focus or lost it. An empty one closes, though not until
/// the pointer is let go: closing moves everything under a press that took the
/// focus, and the click has to land on what was pressed.
fn search_focus(app: &mut App, on: bool) {
    let state = app.part_mut::<State>();
    state.fold = !on && state.search.as_ref().is_some_and(|e| e.text.is_empty());
}

/// The pointer was let go, which an emptied search may be waiting for.
pub fn fold_search(app: &mut App) {
    if app.part_mut::<State>().fold {
        close_search(app);
    }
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
        .on_escape(|app: &mut App, _| close_search(app))
        .on_focus_change(|app: &mut App, on: bool, _: &mut Tx| search_focus(app, on));
    let esc = (!edit.text.is_empty()).then(|| kbd(look, "Esc"));
    Some(
        col()
            .px(8.0)
            .child(row().h(28.0).px(6.0).gap(4.0).items_center().child(field).children(esc)),
    )
}

/// The runs now on screen, in the order they are drawn.
pub fn groups(app: &App) -> Vec<Group<'_>> {
    let state = state(app);
    let query = state
        .search
        .as_ref()
        .map(|e| e.text.trim().to_lowercase())
        .unwrap_or_default();
    let scope = Scope::of(app);
    let matches = |i: &SessionIndexItem| {
        scope.shows(&i.project_path) && (query.is_empty() || i.title.to_lowercase().contains(&query))
    };
    if state.settled {
        let items: Vec<_> = app
            .store
            .settled
            .iter()
            .flatten()
            .filter(|i| matches(i))
            .take(SETTLED)
            .collect();
        return settled_groups(&items, &app.store.projects);
    }
    let mut items = app.store.listed_sessions();
    items.retain(|i| matches(i));
    let live = Live {
        status: &|i| app.store.status(i),
        asking: &|id| app.store.asking_below(id),
        // The pull requests part's to answer, once it holds the marks.
        mark: &|_| None,
        now: app.now,
    };
    live_groups(&items, &live)
}

pub fn list(app: &App) -> El {
    let look = app.look();
    let settled = state(app).settled;
    let scope = Scope::of(app);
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
            (None, false) if !app.store.listed => return list,
            (None, _) if !filter::shown(app, &scope) => return list,
            (None, _) => match (&scope.filter, &scope.space) {
                (Some(_), _) if settled => "Nothing settled in this project.".into(),
                (Some(_), _) => "No tasks in this project.".into(),
                (None, Some(space)) if settled => format!("Nothing settled in {space}."),
                (None, Some(space)) => format!("No tasks in {space}."),
                (None, None) if settled => "Nothing settled yet.".into(),
                (None, None) => "No tasks yet.".into(),
            },
        };
        return list.child(col().px(8.0).py(24.0).child(ui_base::kit::empty(look, note)));
    }
    for (i, group) in groups.iter().enumerate() {
        if i > 0 {
            list = list.child(el().h(16.0));
        }
        let heading = match group {
            Group::Pinned(_) => Some("Pinned".to_string()),
            // Under a filter the label above already names the one project.
            Group::Project(path, _) if scope.filter.is_none() => Some(project_name(app, path)),
            Group::Project(..) | Group::Stage(..) => None,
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

/// What the chords and the digits walk: the bots' chats, then the list as drawn.
pub fn ordered(app: &App) -> Vec<String> {
    let bots = if state(app).settled { &[] } else { &app.store.bots[..] };
    let chats = bots.iter().filter_map(|b| app.store.bot_session(b));
    let groups = groups(app);
    let rows = groups.iter().flat_map(|g| g.rows()).map(|r| r.item);
    chats.chain(rows).map(|i| i.session_id.clone()).collect()
}

/// Selects the row `step` away from the selected one, or the first.
pub fn walk(app: &mut App, step: isize, tx: &mut Tx) {
    let ids = ordered(app);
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

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime};
    use ui_base::fixture;

    use super::*;

    #[test]
    fn the_digits_count_the_bots_then_only_what_the_filter_shows() {
        let mut app = crate::filter::tests::app();
        let all = ordered(&app);
        assert_eq!(all[0], "bot-chat");
        app.prefs.set(crate::scope::FILTER, fixture::DRAY);
        let shown = ordered(&app);
        assert!(shown.len() < all.len() && !shown.contains(&"site".to_string()));
    }

    /// The search field over a control that takes the focus from it.
    fn window() -> Runtime<App> {
        fn view(app: &App, _: &mut Cx<App>) -> El {
            let other = el().key("other").size(100.0, 30.0).role("button").focusable(true);
            let header = header(app).map(|h| h.h(60.0));
            col()
                .size(240.0, 400.0)
                .child(other)
                .children(header)
                .children(search(app))
        }
        let mut app = crate::filter::tests::app();
        app.prefs.set("ade.sidebarWidth", 56.0);
        let mut rt = Runtime::new(app, view, (240.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(open_search);
        rt.frame(0.0);
        rt.frame(0.0);
        assert!(!rt.state.rail(), "a search opens the rail out");
        rt
    }

    fn middle(rt: &Runtime<App>, key: &str) -> (f32, f32) {
        let at = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key));
        let [x, y, w, h] = at.expect("drawn").rect;
        (x + w / 2.0, y + h / 2.0)
    }

    /// Presses `key`, and answers whether the search was up until the release.
    fn press(rt: &mut Runtime<App>, key: &str) -> bool {
        let (x, y) = middle(rt, key);
        rt.pointer_down(x, y);
        rt.frame(0.0);
        let held = state(&rt.state).search.is_some();
        rt.pointer_up(x, y);
        rt.update(|app, _| fold_search(app));
        rt.frame(0.0);
        held
    }

    #[test]
    fn an_empty_search_folds_away_once_a_press_elsewhere_is_let_go() {
        let mut rt = window();
        assert!(press(&mut rt, "other"), "or the click lands on what moved under it");
        assert!(state(&rt.state).search.is_none());
        assert!(rt.state.rail());
    }

    #[test]
    fn a_query_keeps_the_search_up() {
        let mut rt = window();
        rt.update(|app, _| app.part_mut::<State>().search = Some(TextEdit::new("login")));
        rt.frame(0.0);
        press(&mut rt, "other");
        assert!(state(&rt.state).search.is_some());
    }

    #[test]
    fn its_own_button_closes_it_rather_than_opening_it_again() {
        let mut rt = window();
        press(&mut rt, "list/search");
        assert!(state(&rt.state).search.is_none());
    }
}
