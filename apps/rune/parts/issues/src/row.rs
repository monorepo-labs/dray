//! One issue on the page (`IssueRow`).

use dray_core::issues::{Issue, IssueScope, IssueState};
use rune::{Cursor, El, Key, KeyEvent, TextStyle, Tx, icon, row, text};
use ui_base::format::calendar_day;
use ui_base::icons::lucide;
use ui_base::{App, dray_core, fade, type_};
use ui_issues::{IssueName, IssueQuery, Row, data, is_plugin, label_chip, label_dot, open_or_closed, short_identifier};

use crate::glyphs::{self, chip};
use crate::page::{self, LG, MD, SM, Side, State, XXL, XXXL, row_key, state};
use crate::start_ui;

const TABULAR: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::UI
};

pub fn issue_row(app: &App, query: &IssueQuery, issue: &Row, side: Side) -> El {
    let look = app.look();
    let c = &look.c;
    let quiet = c.muted_foreground;
    let state = state(app);
    let width = page::list_width(app);
    let tracker = issue.tracker;
    let flat = open_or_closed(tracker);
    let key = row_key(issue, side);
    let picked = state.cursor.as_ref().is_some_and(|i| i.identifier == issue.identifier);
    let said = |s: &str| text(s).font(type_::UI).color(quiet);

    let number = match tracker {
        _ if flat => 40.0,
        _ if is_plugin(tracker) => 72.0,
        _ => 64.0,
    };
    let number = text(short_identifier(&issue.identifier))
        .font(TABULAR)
        .color(quiet)
        .truncate()
        .w(number)
        .shrink_by(0.0);
    let repo = (flat && query.team_id.is_none() && width >= MD).then(|| {
        let name = issue.team.as_deref().and_then(|t| t.rsplit('/').next());
        said(name.unwrap_or_default()).truncate().w(96.0).shrink_by(0.0)
    });
    let title = text(&issue.title)
        .font(type_::UI)
        .color(c.foreground)
        .truncate()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0);
    let author = issue.author.as_ref().filter(|_| flat && width >= LG).map(|who| {
        row()
            .shrink_by(0.0)
            .items_center()
            .gap(6.0)
            .child(glyphs::person(look, who, 14.0))
            .child(said(&who.name).truncate().max_w(96.0))
    });
    // A dot and a name, so a `Bug` type beside a `bug` label reads as two facts.
    let kind = issue.issue_type.as_ref().filter(|_| width >= XXL).map(|kind| {
        row()
            .shrink_by(0.0)
            .items_center()
            .gap(6.0)
            .child(label_dot(look, kind).shrink_by(0.0))
            .child(said(&kind.name))
    });
    let roomy = width >= XXXL;
    let labels = issue.labels.iter().take(if roomy { 3 } else { 0 });
    let project = issue.project.as_ref().filter(|_| roomy);
    let pulls = (width >= MD && !issue.pull_requests.is_empty()).then(|| {
        let said_as = match issue.pull_requests[..] {
            [one] => format!("#{one}"),
            ref many => format!("{} PRs", many.len()),
        };
        chip(c.border)
            .child(icon(&lucide::GIT_PULL_REQUEST, 12.0).color(quiet))
            .child(said(&said_as))
    });
    // Under "Assigned to me" it is the reader on every row.
    let mine = query.scope == IssueScope::Assigned;
    let assignee = issue.assignee.as_ref().filter(|_| !mine && width >= LG);
    let filed = (width >= SM).then(|| {
        // One with its year takes two lines.
        let day = said(&calendar_day(&issue.created_at, app.now));
        day.wrap().align(rune::Align::End).w(64.0).shrink_by(0.0)
    });

    let fill = look.var("--sidebar-accent");
    let mut e = row()
        .key(key.clone())
        .role("button")
        .label(issue.title.clone())
        .w_full()
        .min_h(40.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .cursor(Cursor::Pointer)
        .hover_group_pointer();
    // The selected row wears no ring: the keys move focus with the selection,
    // and the fill already says which row it is.
    e = if picked {
        e.fill(fill).no_focus_ring()
    } else {
        e.hover_fill(fade(fill, 0.5))
            .focus_ring(2.0, 0.0, look.var("--sidebar-ring"))
    };
    let (press, enter) = (issue.clone(), key.clone());
    let (opened, own) = (issue.clone(), key.clone());
    e.children(
        data(app)
            .plugins()
            .has_priority(tracker)
            .then(|| ui_issues::priority_glyph(app, &key, issue.priority)),
    )
    .child(number)
    .children((!flat).then(|| ui_issues::status_glyph(app, &key, &issue.state, states(app, issue))))
    .children(repo)
    .child(title)
    .child(actions(app, issue, &key))
    .children(author)
    .children(kind)
    .children(labels.map(|label| label_chip(look, label, type_::UI, c.foreground).shrink_by(0.0)))
    .children(project.map(|name| chip(c.border).child(said(name))))
    .children(
        (width >= MD)
            .then(|| start_ui::task_chip(app, &issue.to_ref(), &key))
            .flatten(),
    )
    .children(pulls)
    .children(assignee.map(|who| glyphs::person(look, who, 16.0)))
    .children(filed)
    .on_press(move |app: &mut App, tx: &mut Tx| {
        let mods = tx.mods();
        if !(mods.cmd || mods.ctrl || mods.logo) {
            page::pick(app, Some(press.to_ref()), tx);
        } else if !press.url.is_empty()
            && let Err(e) = tx.open_url(&press.url)
        {
            log::warn!("could not open an issue: {e:?}");
        }
    })
    // By key it opens here whatever is held: only a click goes to the tracker.
    .on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
        let pressed = key.key == Key::Enter || key.key == Key::Text(" ".into());
        let ours = pressed && tx.focused() == Some(own.as_str());
        if ours {
            page::pick(app, Some(opened.to_ref()), tx);
        }
        ours
    })
    .on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| {
        let hovered = &mut app.part_mut::<State>().hovered;
        if on {
            *hovered = Some(enter.clone());
        } else if hovered.as_ref() == Some(&enter) {
            *hovered = None;
        }
    })
}

/// Start task and Send to bot. Their room is kept while they are hidden, so
/// showing them never moves the row under the pointer; a narrow list has none
/// to keep, and its title takes it until then.
fn actions(app: &App, issue: &Issue, row_key: &str) -> El {
    let state = state(app);
    let key = format!("{row_key}/actions");
    let of = row_key.to_string();
    let busy = start_ui::busy(app, issue, row_key);
    let near = |held: &Option<String>| held.as_deref() == Some(row_key);
    let shown = busy || near(&state.acting);
    let mut buttons = start_ui::quick_actions(app, &issue.to_ref(), row_key);
    if !shown {
        buttons = buttons.group_opacity(0.0, 1.0).group_focus_within(key.clone());
    }
    let mut e = row().key(key).child(buttons);
    if page::list_width(app) >= LG {
        e = e.shrink_by(0.0);
    } else {
        // Cut short before the date is, once the title has given all it has.
        e = e.shrink().clip_x();
        if !shown && !near(&state.hovered) {
            e = e.w(0.0);
        }
    }
    e.on_focus_within_change(move |app: &mut App, on: bool, _: &mut Tx| {
        let acting = &mut app.part_mut::<State>().acting;
        if on {
            *acting = Some(of.clone());
        } else if acting.as_ref() == Some(&of) {
            *acting = None;
        }
    })
}

/// The statuses the issue's own team offers. None is ordinary.
fn states<'a>(app: &'a App, issue: &Issue) -> &'a [IssueState] {
    let filters = data(app).page().and_then(|p| p.filters());
    filters.map_or(&[][..], |f| f.states(issue.team.as_deref()))
}

/// Floats whichever of the rows' menus is open. Not from the row itself, which
/// a virtual list builds after the window has gathered what floats.
pub fn menus(app: &App) {
    let (Some(open), Some(page)) = (app.menu.as_ref(), data(app).page()) else {
        return;
    };
    let sides = [(page.list(), Side::Open), (page.settled(), Side::Settled)];
    let mut rows = sides
        .into_iter()
        .flat_map(|(list, side)| list.issues().iter().map(move |i| (i, row_key(i, side))));
    let own = |key: &str| open.id.strip_prefix(key).is_some_and(|rest| rest.starts_with('/'));
    let Some((issue, key)) = rows.find(|(_, key)| own(key)) else {
        return;
    };
    let name = IssueName::from(&**issue);
    ui_issues::float_priority(app, &key, &name, issue.priority);
    ui_issues::float_status(app, &key, &name, &issue.state, states(app, issue));
    if open.id.ends_with("/bots") {
        start_ui::row_bots_menu(app, &issue.to_ref(), open);
    }
}
