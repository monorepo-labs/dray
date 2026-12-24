//! The row over the list: which tracker, whose issues, and what narrows them,
//! with the menus its controls open (`ListGroup.tsx`'s `RepoMenu`, and
//! `NarrowMenu` and `FilterMenu` in `IssuesView.tsx`).

use dray_core::issues::{IssueLabel, IssueScope, IssueTracker};
use rune::{Cursor, El, Icon, Key, KeyEvent, LoopSpec, Side, Tx, icon, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Entry, Item, Menu, Size, Variant, focus_ring, pill_segmented};
use ui_base::{Action, App, Place, Shortcut, dray_core, fade, keycaps, theme::Theme, type_};
use ui_issues::{IssueGroup, IssueQuery, Offered, Page, data, is_plugin, label_dot, open_or_closed, scope_label};

use crate::page::{LG, NEW, State, ask, state};

const REPO: &str = "issues/repo";
const FILTER: &str = "issues/filter";

/// Whose issues each tracker can list, the first of them where it opens.
fn scopes(app: &App, query: &IssueQuery) -> Vec<(IssueScope, &'static str)> {
    use IssueScope::{All, Assigned, Created, Involved};
    let own: &[IssueScope] = match query.tracker {
        IssueTracker::Plugin(_) => return data(app).plugins().scopes(query.tracker),
        IssueTracker::Linear => &[Assigned, Created],
        // With no repository picked, "All" would be everybody's issues.
        IssueTracker::Github if query.team_id.is_none() => &[Involved, Assigned],
        IssueTracker::Github => &[Assigned, All],
        IssueTracker::Gitlab => &[Assigned, Created, All],
    };
    own.iter().map(|&s| (s, scope_label(s))).collect()
}

/// Every control's width is its own text, so the row wraps and none of them shrinks.
pub fn header(app: &App, page: &Page) -> El {
    let query = page.query();
    let scopes = scopes(app, query);
    let mut bar = row()
        .key("issues/header")
        .flex_wrap()
        .shrink_by(0.0)
        .items_center()
        .gap(6.0)
        .px(12.0)
        .pt(12.0)
        // A container is measured inside its padding.
        .on_layout_tx(|app: &mut App, [_, _, w, _], _| app.part_mut::<State>().header_width = w - 24.0)
        .children(switch(app));
    if scopes.len() > 1 {
        for (scope, name) in scopes {
            let on = query.scope == scope;
            let chip = pill(app.look(), &format!("issues/scope/{scope:?}"), on)
                .checked(on)
                .label(name)
                .child(ink(app.look(), on, text(name).font(type_::UI)))
                .on_press(move |app: &mut App| ask(app, |q| q.scope = scope));
            bar = bar.child(chip);
        }
    }
    if open_or_closed(query.tracker) {
        let at = usize::from(query.settled);
        let half = |(i, name): (usize, &str)| (name.to_string(), segment(app.look(), name, i == at));
        let halves = ["Open", "Closed"].into_iter().enumerate().map(half).collect();
        let states = pill_segmented(app.look(), "issues/state", "Issue state", halves, at, |i, e| {
            e.on_press(move |app: &mut App| ask(app, |q| q.settled = i == 1))
        });
        bar = bar.child(states.shrink_by(0.0).ml(4.0));
    }
    // It counts for nothing when the row breaks, then takes what the first line
    // has left: the group sits right while it fits, and left once it wraps.
    bar.child(row().flex_basis(0.0).grow(1.0)).child(narrowing(app, page))
}

/// A segment's word, in the ink its side of the switch takes.
pub fn segment(look: &Theme, name: &str, on: bool) -> El {
    let word = text(name).font(type_::UI);
    match on {
        true => word.color(look.c.foreground),
        false => word.color(look.c.muted_foreground).group_color(look.c.foreground),
    }
}

fn narrowing(app: &App, page: &Page) -> El {
    let look = app.look();
    let tracker = page.tracker();
    let mut group = row().flex_wrap().max_w_full().shrink_by(0.0).items_center().gap(6.0);
    if open_or_closed(tracker) {
        group = group.children(repo_button(app, page));
    }
    if is_plugin(tracker) {
        group = group.children(narrow_button(app, page, &PROJECT));
    }
    if tracker == IssueTracker::Linear {
        group = group.children(filter_button(app, page));
    } else {
        group = group
            .children(narrow_button(app, page, &TYPE))
            .children(narrow_button(app, page, &LABEL));
    }
    let refresh = refresh_button(look, "issues/refresh", 14.0, page.loading())
        .help_keys(keycaps(app, Shortcut::PanelRefresh))
        .on_press(|app: &mut App| ui_issues::refresh_page(app));
    group = group.child(refresh);
    let all = data(app);
    let mut rows = all.trackers().on_issues().into_iter();
    if rows.any(|r| r.account.is_some() && all.plugins().can_create(r.id)) {
        group = group.child(new_button(app));
    }
    group
}

/// The page's and the pane's: it turns while a read is out.
pub fn refresh_button(look: &Theme, key: &str, size: f32, turning: bool) -> El {
    let c = look.c.muted_foreground;
    let mut glyph = icon(&lucide::REFRESH_CW, size).color(fade(c, 0.6)).group_color(c);
    if turning {
        glyph = glyph.looping(LoopSpec::rotation(1.0));
    }
    Button::new(key)
        .name("Refresh")
        .leading(glyph)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .build(look)
        .help("Refresh")
        .help_side(Side::Left)
}

fn new_button(app: &App) -> El {
    let look = app.look();
    let word = text("issue")
        .font(rune::TextStyle {
            size: 12.8,
            line_height: 20.0,
            ..type_::medium(type_::UI)
        })
        .color(look.c.button_primary_foreground)
        .ml(-2.0);
    let mut button = Button::new(NEW)
        .label("New")
        .name("New issue")
        .icon(&lucide::PLUS)
        .size(Size::Sm);
    if state(app).header_width >= LG {
        button = button.trailing(word);
    }
    button.build(look).on_press(|app: &mut App, tx: &mut rune::Tx| {
        let Some(query) = data(app).page().map(|p| p.query().clone()) else {
            return;
        };
        let place = if is_plugin(query.tracker) {
            query.project_id
        } else {
            query.team_id
        };
        app.act(Action::NewIssue(Some((query.tracker, place))), tx);
    })
}

/// The page's name is the tracker on it, and the way to another.
pub fn switch(app: &App) -> Option<El> {
    Some(app.draw(Place::TrackerSwitch)?.shrink_by(0.0))
}

fn repo_button(app: &App, page: &Page) -> Option<El> {
    let look = app.look();
    let query = page.query();
    page.filters().filter(|f| !f.teams.is_empty())?;
    let gitlab = query.tracker == IssueTracker::Gitlab;
    let on = query.team_id.is_some();
    let rest = if gitlab { "Project" } else { "All repositories" };
    // The owner is a word the same for most of the list. The menu's rows carry it.
    let name = query
        .team_id
        .as_deref()
        .map_or(rest, |r| r.split_once('/').map_or(r, |(_, name)| name));
    let mark = if gitlab { &dray::GIT_LAB } else { &dray::GIT_HUB };
    Some(menu_pill(
        look,
        REPO,
        on,
        Mark::Icon(mark),
        name,
        app.menu(REPO).is_some(),
    ))
}

/// One way to narrow the list, wearing its value.
struct Narrow {
    menu: &'static str,
    title: &'static str,
    any: &'static str,
    glyph: &'static Icon,
    options: fn(Offered) -> Vec<Choice>,
    value: fn(&IssueQuery) -> Option<&String>,
    set: fn(&mut IssueQuery, Option<String>),
}

struct Choice {
    id: String,
    name: String,
    label: Option<IssueLabel>,
}

/// Labels and types are picked by name, having no id of their own.
fn by_name(labels: &[IssueLabel]) -> Vec<Choice> {
    let choice = |l: &IssueLabel| Choice {
        id: l.name.clone(),
        name: l.name.clone(),
        label: Some(l.clone()),
    };
    labels.iter().map(choice).collect()
}

static PROJECT: Narrow = Narrow {
    menu: "issues/project",
    title: "Project",
    any: "All projects",
    glyph: &lucide::FOLDER,
    options: |f| {
        let choice = |p: &IssueGroup| Choice {
            id: p.id.clone(),
            name: p.name.clone(),
            label: None,
        };
        f.projects.iter().map(choice).collect()
    },
    value: |q| q.project_id.as_ref(),
    // The label and type go with it, being one project's own.
    set: |q, to| (q.project_id, q.label, q.issue_type) = (to, None, None),
};

static TYPE: Narrow = Narrow {
    menu: "issues/type",
    title: "Type",
    any: "Any type",
    glyph: &lucide::SHAPES,
    options: |f| by_name(f.issue_types),
    value: |q| q.issue_type.as_ref(),
    set: |q, to| q.issue_type = to,
};

static LABEL: Narrow = Narrow {
    menu: "issues/label",
    title: "Label",
    any: "All labels",
    glyph: &lucide::TAG,
    options: |f| by_name(f.labels),
    value: |q| q.label.as_ref(),
    set: |q, to| q.label = to,
};

fn narrow_button(app: &App, page: &Page, narrow: &'static Narrow) -> Option<El> {
    let query = page.query();
    let options = page.filters().map(narrow.options).unwrap_or_default();
    if options.is_empty() {
        return None;
    }
    let value = (narrow.value)(query);
    let picked = options.iter().find(|o| Some(&o.id) == value);
    let mark = match picked.and_then(|o| o.label.as_ref()) {
        Some(label) => Mark::Dot(label),
        None => Mark::Icon(narrow.glyph),
    };
    let name = picked
        .map(|o| o.name.as_str())
        .or(value.map(String::as_str))
        .unwrap_or(narrow.title);
    let open = app.menu(narrow.menu).is_some();
    Some(menu_pill(app.look(), narrow.menu, value.is_some(), mark, name, open))
}

/// Linear's team and project, behind one control. A list of one is no choice.
fn filter_button(app: &App, page: &Page) -> Option<El> {
    let (query, filters) = (page.query(), page.filters()?);
    if filters.teams.len() < 2 && filters.projects.len() < 2 {
        return None;
    }
    let look = app.look();
    let c = &look.c;
    let glyph = icon(&lucide::SLIDERS_HORIZONTAL, 14.0);
    let open = app.menu(FILTER).is_some();
    let glyph = if open || query.team_id.is_some() || query.project_id.is_some() {
        glyph.color(c.foreground)
    } else {
        glyph
            .color(fade(c.muted_foreground, 0.6))
            .group_color(c.muted_foreground)
    };
    let button = Button::new(FILTER)
        .name("Filters")
        .leading(glyph)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .menu_open(open)
        .build(look);
    Some(
        button
            .on_press(|app: &mut App| below(app, FILTER))
            .on_key(|app: &mut App, key: &KeyEvent, tx: &mut Tx| opens(app, FILTER, key, tx)),
    )
}

/// A pill whose fill says it is on.
fn pill(look: &Theme, key: &str, on: bool) -> El {
    let e = row()
        .key(key)
        .role("button")
        .shrink_by(0.0)
        .items_center()
        .gap(4.0)
        .px(10.0)
        .py(4.0)
        .radius(999.0)
        .cursor(Cursor::Pointer)
        .hover_group();
    let e = if on { e.fill(look.var("--sidebar-accent")) } else { e };
    focus_ring(look, e)
}

fn ink(look: &Theme, on: bool, e: El) -> El {
    match on {
        true => e.color(look.var("--sidebar-accent-foreground")),
        false => e.color(look.c.muted_foreground).group_color(look.c.foreground),
    }
}

enum Mark<'a> {
    Icon(&'static Icon),
    Dot(&'a IssueLabel),
}

fn menu_pill(look: &Theme, menu: &'static str, on: bool, mark: Mark, name: &str, open: bool) -> El {
    let mark = match mark {
        Mark::Icon(glyph) => ink(look, on, icon(glyph, 14.0)),
        Mark::Dot(label) => label_dot(look, label).shrink_by(0.0),
    };
    let name_el = text(name).font(type_::UI).truncate().max_w(160.0);
    pill(look, menu, on)
        .label(name)
        .expanded(open)
        .child(mark)
        .child(ink(look, on, name_el))
        .child(ink(look, on, icon(&lucide::CHEVRON_DOWN, 12.0)).dim(0.6))
        .on_press(move |app: &mut App| below(app, menu))
        .on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| opens(app, menu, key, tx))
}

pub fn chevron(ink: rune::Color, size: f32) -> El {
    icon(&lucide::CHEVRON_DOWN, size).color(ink).dim(0.6)
}

/// ↓ opens a menu too, from its own button.
pub fn opens(app: &mut App, menu: &str, key: &KeyEvent, tx: &Tx) -> bool {
    let mods = tx.mods();
    let down = key.key == Key::Down && !(mods.cmd || mods.ctrl || mods.alt || mods.shift);
    if down {
        below(app, menu);
    }
    down
}

/// Opens a menu under the button that carries its name.
pub fn below(app: &mut App, menu: &str) {
    app.open_menu(menu, At::Key(menu.into(), Side::Bottom));
}

/// Floats whichever of the header's menus is open.
pub fn menus(app: &App) {
    let (Some(open), Some(page)) = (app.menu.as_ref(), data(app).page()) else {
        return;
    };
    let id = open.id.as_str();
    let menu = |entries| Menu::new(id, open.at.clone(), entries);
    let menu = match id {
        REPO => menu(repo_rows(page)).width(256.0),
        FILTER => menu(filter_rows(page)).width(224.0).align_end(),
        _ => {
            let Some(narrow) = [&PROJECT, &TYPE, &LABEL].into_iter().find(|n| n.menu == id) else {
                return;
            };
            menu(narrow_rows(app.look(), page, narrow))
                .width(224.0)
                .max_height(384.0)
                .align_end()
        }
    };
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

fn repo_rows(page: &Page) -> Vec<Entry<App>> {
    let query = page.query();
    let gitlab = query.tracker == IssueTracker::Gitlab;
    let (heading, any) = if gitlab {
        ("Project", "All projects")
    } else {
        ("Repository", "All repositories")
    };
    let row = |name: &str, repo: Option<String>| {
        let on = query.team_id == repo;
        let pick = move |app: &mut App, _: &mut rune::Tx| pick_repo(app, repo.clone());
        Entry::Item(Item::new(name).checked(on).on_select(pick))
    };
    let mut rows = vec![Entry::Label(heading.into()), row(any, None), Entry::Separator];
    let repos = page.filters().map_or(&[][..], |f| f.teams);
    rows.extend(repos.iter().map(|r| row(&r.name, Some(r.id.clone()))));
    rows
}

/// The label and type go with it: both belong to the repository, so one carried
/// across would narrow the new list by a name it has never heard of.
fn pick_repo(app: &mut App, repo: Option<String>) {
    ask(app, |q| {
        if q.tracker == IssueTracker::Github {
            q.scope = match repo {
                Some(_) => IssueScope::Assigned,
                None => IssueScope::Involved,
            };
        }
        (q.team_id, q.label, q.issue_type) = (repo, None, None);
    });
}

fn narrow_rows(look: &Theme, page: &Page, narrow: &'static Narrow) -> Vec<Entry<App>> {
    let value = (narrow.value)(page.query());
    let set = |to: Option<String>| move |app: &mut App, _: &mut rune::Tx| ask(app, |q| (narrow.set)(q, to.clone()));
    let mut rows = vec![
        Entry::Label(narrow.title.into()),
        Item::new(narrow.any)
            .checked(value.is_none())
            .on_select(set(None))
            .into(),
    ];
    for option in page.filters().map(narrow.options).unwrap_or_default() {
        let on = value == Some(&option.id);
        // The row already on is what clears it.
        let to = (!on).then(|| option.id.clone());
        let mut item = Item::new(option.name).checked(on).on_select(set(to));
        if let Some(label) = &option.label {
            item = item.mark(label_dot(look, label).shrink_by(0.0));
        }
        rows.push(item.into());
    }
    rows
}

fn filter_rows(page: &Page) -> Vec<Entry<App>> {
    let query = page.query();
    type Set = fn(&mut IssueQuery, Option<String>);
    let mut rows = Vec::new();
    let mut section = |title: &str, any: &str, options: &[IssueGroup], value: &Option<String>, set: Set| {
        if options.len() < 2 {
            return;
        }
        let pick = |to: Option<String>| move |app: &mut App, _: &mut rune::Tx| ask(app, |q| set(q, to.clone()));
        rows.push(Entry::Label(title.into()));
        rows.push(Item::new(any).checked(value.is_none()).on_select(pick(None)).into());
        for option in options {
            let on = value.as_ref() == Some(&option.id);
            let to = (!on).then(|| option.id.clone());
            rows.push(Item::new(&option.name).checked(on).on_select(pick(to)).into());
        }
    };
    if let Some(f) = page.filters() {
        section("Team", "All teams", f.teams, &query.team_id, |q, to| q.team_id = to);
        section("Project", "All projects", f.projects, &query.project_id, |q, to| {
            q.project_id = to
        });
        if f.projects.len() > 1 {
            let at = rows.iter().rposition(|e| matches!(e, Entry::Label(_))).unwrap_or(0);
            rows.insert(at, Entry::Separator);
        }
    }
    rows
}
