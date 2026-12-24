//! Which branch: the one checked out here (`BranchSelector.tsx`), or the one a
//! worktree starts on (`WorktreeBranchSelector.tsx`).

use rune::{El, TextEdit, Tx, row, text, text_input};
use ui_base::icons::dray;
use ui_base::kit::{Entry, Item, Menu, grow};
use ui_base::{App, fade, radius, type_};

use super::{BASE, BRANCH, Trigger, below, glyph, lit, said, words};
use crate::branches::options;
use crate::state::{self, State};

/// Past this many branches the menu grows a filter.
const FILTER_FROM: usize = 8;

/// What a sandbox's worktree starts from. It clones the repo afresh, so a
/// branch only this checkout holds means nothing there.
pub fn fixed(app: &App) -> Option<El> {
    let base = state::start(app).branches.as_ref()?.default_base.as_ref()?;
    let quiet = fade(app.look().c.muted_foreground, 0.6);
    let label = text(format!("from {base}")).font(type_::UI).color(quiet).truncate();
    Some(row().min_w(0.0).px(6.0).child(label))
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
    let waiting = start.pending.is_some();
    let e = Trigger {
        key: BRANCH,
        glyph: glyph(app, BRANCH, &dray::GIT_BRANCH),
        label: words(app, BRANCH, label),
        name: label,
        max: 160.0,
        disabled: waiting,
    }
    .build(app);
    // The question about the last pick is up, and a second would jump it.
    Some(if waiting {
        e
    } else {
        e.on_press(|app: &mut App| app.open_menu(BRANCH, below(BRANCH)))
    })
}

pub fn menu(app: &App) {
    let Some(open) = app.menu(BRANCH) else { return };
    let start = state::start(app);
    let Some(list) = &start.branches else { return };
    let mut entries: Vec<Entry<App>> = Vec::new();
    // A heads-up that the next pick asks something first.
    if list.dirty > 0 {
        let changes = if list.dirty == 1 { "change" } else { "changes" };
        entries.push(Entry::Quiet(format!("{} uncommitted {changes}", list.dirty)));
    }
    for branch in &list.branches {
        let own = branch.clone();
        entries.push(
            Item::new(branch)
                .checked(start.branch.as_ref() == Some(branch))
                .on_select(move |app: &mut App, _: &mut Tx| state::select_branch(app, own.clone()))
                .into(),
        );
    }
    let menu = Menu::new("new-task/branch-menu", open.at.clone(), entries)
        // As wide as its trigger in React, which is never past this.
        .width(176.0)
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
    Some(
        Trigger {
            key: BASE,
            glyph: glyph(app, BASE, &dray::GIT_BRANCH),
            label: words(app, BASE, label.clone()),
            name: &label,
            max: 192.0,
            disabled: false,
        }
        .build(app)
        .on_press(|app: &mut App| {
            app.part_mut::<State>().filter = TextEdit::new("");
            state::refresh_branches(app);
            app.open_menu(BASE, below(BASE));
        }),
    )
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

    let line = |name: &str, aside: Option<&str>| {
        let words = said(look, name)
            .wrap_anywhere()
            .max_lines(2)
            .shrink()
            .help_when_truncated(name)
            .help_side(rune::Side::Right)
            .help_delay(0.4);
        let aside = aside.map(|a| {
            let word = lit(look, text(a.to_string()).font(type_::UI).color(fade(quiet, 0.6)));
            row().pl(18.0).child(word)
        });
        let line = row().items_center().child(words);
        match aside {
            Some(aside) => line.child(grow()).child(aside),
            None => line,
        }
    };
    let entry = |name: &str, picked: Option<String>, aside: Option<&str>| -> Entry<App> {
        Item::new(name)
            .content(line(name, aside))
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
        entries.push(Entry::Quiet("Local".into()));
    }
    for name in &found.local {
        entries.push(entry(name, Some(name.clone()), None));
    }
    if browsing && !found.remote.is_empty() {
        entries.push(Entry::Quiet("On remote".into()));
    }
    for name in &found.remote {
        entries.push(entry(name, Some(name.clone()), (!browsing).then_some("remote")));
    }
    if entries.is_empty() && !browsing {
        entries.push(Entry::Quiet("No branch matches".into()));
    }
    let mut menu = Menu::new("new-task/base-menu", open.at.clone(), entries)
        .width_between(208.0, 320.0)
        .max_height(320.0)
        .ui_text();
    if list.branches.len() + list.remote_branches.len() > FILTER_FROM {
        let field = text_input(filter, type_::UI)
            .key("new-task/base-filter")
            .single_line()
            .placeholder("Filter branches", fade(quiet, 0.6))
            .color(look.var("--popover-foreground"))
            .label("Filter branches")
            .grow(1.0)
            .no_focus_ring()
            .autofocus()
            .on_edit(|app: &mut App| &mut app.part_mut::<State>().filter);
        menu = menu.head(row().mb(4.0).px(8.0).py(4.0).radius(radius::MD).child(field));
    }
    app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
}
