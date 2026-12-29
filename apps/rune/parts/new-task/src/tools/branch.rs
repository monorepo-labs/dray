//! Which branch: the one checked out here (`BranchSelector.tsx`), or the one a
//! worktree starts on (`WorktreeBranchSelector.tsx`).

use rune::{El, Key, KeyEvent, TextEdit, Tx, row, text, text_input};
use ui_base::icons::dray;
use ui_base::kit::{Entry, Item, Menu, grow};
use ui_base::{App, fade, radius, type_};

use super::{BASE, BRANCH, Trigger, aside, drawn, glyph, lit, said, words};
use crate::branches::options;
use crate::state::{self, State};

/// Past this many branches the menu grows a filter.
const FILTER_FROM: usize = 8;
const FILTER: &str = "new-task/base-filter";
const MENU: &str = "new-task/base-menu";

/// What a sandbox's worktree starts from. It clones the repo afresh, so a
/// branch only this checkout holds means nothing there.
pub fn fixed(app: &App) -> Option<El> {
    let base = state::start(app).branches.as_ref()?.default_base.as_ref()?;
    let quiet = fade(app.look().c.muted_foreground, 0.6);
    let label = text(format!("from {base}")).font(type_::UI).color(quiet).truncate();
    Some(row().min_w(0.0).px(6.0).child(label))
}

/// In a narrow toolbar the branch is cut first, down to its glyph, and the
/// project only by what is still missing.
fn gives_way(e: El) -> El {
    e.shrink_by(1000.0).min_w(28.0)
}

pub fn trigger(app: &App) -> Option<El> {
    let start = state::start(app);
    // A folder that is no repo has none, and an empty picker is worse than none.
    let list = start.branches.as_ref().filter(|b| !b.branches.is_empty())?;
    let label = start
        .branch
        .as_deref()
        .or(list.current.as_deref())
        .unwrap_or("detached");
    let held = state::holds_branch(app);
    let trigger = Trigger {
        key: BRANCH,
        glyph: glyph(app, BRANCH, &dray::GIT_BRANCH),
        label: words(app, BRANCH, label),
        name: label,
        max: 160.0,
        disabled: held,
    };
    // The question about the last pick is up, or its answer is out, and a
    // second would jump it.
    Some(gives_way(match held {
        true => trigger.build(app),
        false => trigger.opens(app, |_| {}),
    }))
}

pub fn menu(app: &App) {
    let Some(open) = app.menu(BRANCH) else { return };
    let start = state::start(app);
    let Some(list) = &start.branches else { return };
    let mut entries: Vec<Entry<App>> = Vec::new();
    // A heads-up that the next pick asks something first.
    if list.dirty > 0 {
        let changes = if list.dirty == 1 { "change" } else { "changes" };
        entries.push(aside(app.look(), format!("{} uncommitted {changes}", list.dirty)));
    }
    for branch in &list.branches {
        let own = branch.clone();
        entries.push(
            Item::new(branch)
                .truncate()
                .checked(start.branch.as_ref() == Some(branch))
                .on_select(move |app: &mut App, _: &mut Tx| state::select_branch(app, own.clone()))
                .into(),
        );
    }
    let menu = Menu::new("new-task/branch-menu", open.at.clone(), entries)
        .min_width(176.0)
        .ui_text();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

pub fn base_trigger(app: &App) -> Option<El> {
    let start = state::start(app);
    let list = start.branches.as_ref()?;
    // One branch and no remote: nothing to pick between, or worth saying.
    if list.default_base.is_none() && list.branches.len() + list.remote_branches.len() < 2 {
        return None;
    }
    let from = start.base.as_ref().or(list.default_base.as_ref());
    // React writes nothing after "from" on a detached head.
    let from = from.or(list.current.as_ref()).map_or("", String::as_str);
    let label = format!("from {from}");
    Some(gives_way(
        Trigger {
            key: BASE,
            glyph: glyph(app, BASE, &dray::GIT_BRANCH),
            label: words(app, BASE, label.clone()),
            name: &label,
            max: 192.0,
            disabled: false,
        }
        .opens(app, |app| {
            app.part_mut::<State>().filter = TextEdit::new("");
            state::refresh_branches(app);
        }),
    ))
}

pub fn base_menu(app: &App) {
    let Some(open) = app.menu(BASE) else { return };
    let start = state::start(app);
    let Some(list) = &start.branches else { return };
    let look = app.look();
    let quiet = look.c.muted_foreground;
    let filter = &state::of(app).filter;
    let query = filter.text.trim();
    let found = options(list, query);

    let line = |name: &str, note: Option<&str>, picked: bool| {
        let words = said(look, name)
            .wrap_anywhere()
            .max_lines(2)
            .shrink()
            .help_when_truncated(name)
            .help_side(rune::Side::Right)
            .help_delay(0.4);
        let note = note.map(|a| {
            let word = lit(look, text(a.to_string()).font(type_::UI).color(fade(quiet, 0.6)));
            row().shrink_by(0.0).pl(18.0).child(word)
        });
        let line = row().child(words);
        let line = match note {
            Some(note) => line.child(grow()).child(note),
            None => line,
        };
        drawn(look, line, picked, true)
    };
    let entry = |name: &str, picked: Option<String>, note: Option<&str>| -> Entry<App> {
        Item::new(name)
            .drawn(line(name, note, start.base == picked))
            .checked(start.base == picked)
            .on_select(move |app: &mut App, _: &mut Tx| {
                state::pick_base(app, picked.clone());
                state::settle(app);
            })
            .into()
    };
    // Browsing groups by where a branch lives; a query ranks them flat.
    let browsing = query.is_empty();
    let mut entries: Vec<Entry<App>> = Vec::new();
    if let Some(name) = &found.default {
        entries.push(entry(name, None, Some("latest")));
    }
    if browsing && !found.local.is_empty() && !found.remote.is_empty() {
        entries.push(aside(look, "Local"));
    }
    for name in &found.local {
        entries.push(entry(name, Some(name.clone()), None));
    }
    if browsing && !found.remote.is_empty() {
        entries.push(aside(look, "On remote"));
    }
    for name in &found.remote {
        entries.push(entry(name, Some(name.clone()), (!browsing).then_some("remote")));
    }
    if entries.is_empty() && !browsing {
        entries.push(aside(look, "No branch matches"));
    }
    let filters = list.branches.len() + list.remote_branches.len() > FILTER_FROM;
    if filters {
        // One past its place now, the field going in ahead of it.
        let first = entries.iter().position(|e| matches!(e, Entry::Item(_)));
        let first = first.map(|i| format!("{MENU}/{}", i + 1));
        let field = text_input(filter, type_::UI)
            .key(FILTER)
            .single_line()
            .placeholder("Filter branches", fade(quiet, 0.6))
            .color(look.var("--popover-foreground"))
            .label("Filter branches")
            .grow(1.0)
            .no_focus_ring()
            .on_edit(|app: &mut App| &mut app.part_mut::<State>().filter)
            .on_input_key(move |_: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                if let (Key::Down, Some(first)) = (&ev.key, &first) {
                    tx.focus(first.clone(), true);
                }
                // The menu would take these for its rows.
                matches!(ev.key, Key::Down | Key::Up)
            });
        let field = row().mb(4.0).px(8.0).py(4.0).radius(radius::MD).child(field);
        entries.insert(0, Entry::El(field));
    }
    let mut menu = Menu::new(MENU, open.at.clone(), entries)
        .auto_width()
        .min_width(208.0)
        .max_width(320.0)
        .max_height(320.0)
        .ui_text();
    if filters {
        menu = menu.first(FILTER);
    }
    app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
}
