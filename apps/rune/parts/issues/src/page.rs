//! The page: its states, its search box, its list and its foot.

use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;

use dray_core::issues::{Issue, IssueRef, IssueScope, IssueStateKind, IssueTracker};
use rune::{El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Folds, Size, Variant, divider, empty, group_header_marked, kbd, spinner};
use ui_base::store::Read;
use ui_base::theme::SCROLL_BAR;
use ui_base::{Action, App, PanelTab, Place, Shortcut, dray_core, keycaps, type_};
use ui_issues::{
    GROUPS, ISSUE_PAGE, IssueQuery, IssueUnavailable, Page, Row, data, is_plugin, is_settled, open_or_closed,
    page_tracker, state_icon, tracker_id,
};

use crate::{header, row as issue_row, start};

/// Tailwind's container breakpoints, which the rows' columns drop out at.
pub const SM: f32 = 384.0;
pub const MD: f32 = 448.0;
pub const LG: f32 = 512.0;
pub const XXL: f32 = 672.0;
pub const XXXL: f32 = 768.0;

pub const NEW: &str = "issues/new";
const SEARCH: &str = "issues/search";
/// What every key in the list starts with, so the arrows know they are in it.
const LIST: &str = "issues/list/";

/// Which of the page's two lists a row is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Open,
    Settled,
}

#[derive(Default)]
pub struct State {
    /// The row the keys act on: the open one, or the one last opened. Kept once
    /// the pane shuts, so ⌘E and Return have something to reopen.
    pub cursor: Option<IssueRef>,
    list_width: f32,
    /// Whether the list is too tall for its box: then a bar takes its room from the rows.
    overflows: bool,
    pub header_width: f32,
    /// The row under the pointer, which gives its buttons room in a narrow list.
    pub hovered: Option<String>,
    /// The row whose buttons hold the focus.
    pub acting: Option<String>,
    pub search: TextEdit,
    searching: bool,
    folds: Folds,
    /// The tracker whose groups those are.
    folds_of: Option<IssueTracker>,
    /// How far down the list is, and where it goes back to as the page returns.
    scrolled: Rc<Cell<f32>>,
    back_to: Option<f32>,
}

impl State {
    /// The room a row has, which decides its columns.
    pub fn rows_width(&self) -> f32 {
        self.list_width - self.gutter()
    }

    fn gutter(&self) -> f32 {
        if self.overflows { SCROLL_BAR } else { 0.0 }
    }
}

pub fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// Opens an issue in the pane, or shuts it.
pub fn pick(app: &mut App, issue: Option<IssueRef>, tx: &mut Tx) {
    let panel = issue.as_ref().map(|_| PanelTab::Issue);
    if let Some(issue) = &issue {
        app.part_mut::<State>().cursor = Some(issue.clone());
        start::compose(app, issue);
    } else {
        start::shut(app);
    }
    ui_issues::pick_issue(app, issue);
    app.act(Action::Panel(panel), tx);
}

/// Changes what the list is asked.
pub fn ask(app: &mut App, change: impl FnOnce(&mut IssueQuery)) {
    let Some(page) = data(app).page() else { return };
    let mut query = page.query().clone();
    change(&mut query);
    ui_issues::set_query(app, query);
    // Folds last as long as the groups do, and a list being read has none.
    if data(app).page().is_none_or(|p| !p.list().loaded()) {
        unfold(app);
    }
}

/// Another tracker's groups are not the ones folded.
pub fn unfold(app: &mut App) {
    app.part_mut::<State>().folds = Folds::default();
}

/// Selected rather than only focused, so pressing it on a query replaces it.
pub fn focus_search(app: &mut App, tx: &mut Tx) {
    let search = &mut app.part_mut::<State>().search;
    search.set_selection(0, search.text.len());
    tx.focus(SEARCH, false);
}

/// Empties a field in place: a new `TextEdit` would drop the caret out of it.
pub fn clear(field: &mut TextEdit) {
    field.set_selection(0, field.text.len());
    field.insert("");
}

/// Signs in again to the tracker on the page.
fn reconnect(app: &mut App, tx: &mut Tx) {
    if let Some(here) = page_tracker(app) {
        app.act(Action::ConnectTracker(tracker_id(here.id).into()), tx);
    }
}

pub fn page(app: &App) -> El {
    let shell = col()
        .key("issues")
        .w_full()
        .h_full()
        .min_h(0.0)
        .on_mount(|app: &mut App, tx: &mut Tx| {
            ui_issues::show_page(app, true);
            // The pane comes back with the page.
            if let Some(issue) = data(app).picked().cloned() {
                start::compose(app, &issue);
                app.act(Action::Panel(Some(PanelTab::Issue)), tx);
            }
            // A task's chip names finished tasks too.
            if app.store.settled.is_none() {
                app.read(Read::Settled);
            }
        })
        .on_unmount(|app: &mut App, tx: &mut Tx| {
            ui_issues::show_page(app, false);
            start::shut(app);
            let state = app.part_mut::<State>();
            state.back_to = Some(state.scrolled.get());
            app.act(Action::NewIssue(None), tx);
        });
    let all = data(app);
    // Nothing until it is known what is connected: a first screen drawn for a
    // frame at launch reads as having lost the reader's trackers.
    if all.trackers().view().is_none() {
        let failed = all.trackers().failed().map(|why| {
            let retry = |app: &mut App, _: &mut Tx| ui_issues::read_trackers(app);
            notice(app, "Couldn't read your issue trackers.", Some(why), "Retry", retry)
        });
        return shell.children(failed);
    }
    let Some(here) = page_tracker(app) else {
        return shell.children(app.draw(Place::FirstTracker));
    };
    header::menus(app);
    if here.account.is_none() && !here.reading {
        let said = format!("{} is signed out.", all.plugins().name(here.id));
        let bar = row().shrink_by(0.0).items_center().px(12.0).pt(12.0);
        return shell.child(bar.children(header::switch(app))).child(notice(
            app,
            &said,
            None,
            "Connect it again",
            reconnect,
        ));
    }
    let Some(page) = all.page() else { return shell };
    issue_row::menus(app);
    shell
        .child(header::header(app, page))
        .child(search(app, page.tracker()))
        .children(banners(app, page))
        .child(list(app, page))
        .children(foot(app, page))
}

/// The page with nothing to list, and the press that mends it.
fn notice(
    app: &App,
    said: &str,
    detail: Option<&str>,
    action: &str,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let look = app.look();
    let line = |s: &str, ink| text(s).font(type_::UI).color(ink).align(rune::Align::Center).wrap();
    col()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(12.0)
        .px(24.0)
        .child(line(said, look.c.foreground))
        .children(detail.map(|why| line(why, look.c.muted_foreground).max_w(448.0)))
        .child(outline(app, "issues/notice", action).on_press(press))
}

fn outline(app: &App, key: &str, label: &str) -> El {
    let button = Button::new(key).label(label).variant(Variant::Outline).size(Size::Sm);
    button.build(app.look()).shrink_by(0.0)
}

fn search(app: &App, tracker: IssueTracker) -> El {
    let look = app.look();
    let c = &look.c;
    let edit = &state(app).search;
    let name = format!("Search {}", data(app).plugins().name(tracker));
    let style = TextStyle {
        line_height: 20.0,
        ..TextStyle::new(14.0, 400.0)
    };
    let typed = |app: &mut App| {
        let typed = state(app).search.text.clone();
        ask(app, |q| q.text = Some(typed).filter(|t| !t.is_empty()));
    };
    let field = text_input(edit, style)
        .key(SEARCH)
        .single_line()
        .spellcheck(false)
        .grow(1.0)
        .color(c.foreground)
        .placeholder(name.clone(), c.muted_foreground)
        .label(name)
        .no_focus_ring()
        .on_edit(|app: &mut App| &mut app.part_mut::<State>().search)
        .on_input_change(move |app: &mut App, _| typed(app))
        // Drops the query and keeps the caret: a second search ready to be typed.
        .on_input_key(move |app: &mut App, key, _| {
            let escape = key.key == Key::Escape;
            if escape && !state(app).search.text.is_empty() {
                clear(&mut app.part_mut::<State>().search);
                typed(app);
            }
            // Taken over an empty field too, or Rune blurs it.
            escape
        })
        .on_focus_within_change(|app: &mut App, on, _| app.part_mut::<State>().searching = on);
    let caps = if !state(app).searching {
        keycaps(app, Shortcut::IssuesSearch)
    } else if edit.text.is_empty() {
        Vec::new()
    } else {
        vec!["Esc".into()]
    };
    row()
        // Another tracker is asked another question, so the box starts over with it.
        .key(format!("issues/search/{}", tracker_id(tracker)))
        .on_mount(move |app: &mut App, _: &mut Tx| {
            if app.part_mut::<State>().folds_of.replace(tracker) != Some(tracker) {
                unfold(app);
            }
            let asked = data(app)
                .page()
                .and_then(|p| p.query().text.clone())
                .unwrap_or_default();
            if state(app).search.text != asked {
                app.part_mut::<State>().search = TextEdit::new(asked);
            }
        })
        .h(44.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .child(icon(&lucide::SEARCH, 16.0).color(c.muted_foreground))
        .child(field)
        .child(row().gap(4.0).children(caps.iter().map(|cap| kbd(look, cap))))
}

/// A failed refresh leaves what was read on screen, and this says it is stale.
fn banners(app: &App, page: &Page) -> Vec<El> {
    let look = app.look();
    let (list, tracker) = (page.list(), page.tracker());
    let all = data(app).plugins();
    let line = |s: String, ink| text(s).font(type_::UI).color(ink).wrap();
    let strip = |e: El| {
        let strip = row().shrink_by(0.0).items_center().gap(12.0).px(12.0).py(8.0);
        col()
            .shrink_by(0.0)
            .child(strip.child(e.grow(1.0).flex_basis(0.0).min_w(0.0)))
            .child(divider(look))
    };
    let mut rows = Vec::new();
    if let Some(why) = list.unavailable() {
        let refused = *why == IssueUnavailable::Unauthorized;
        let said = if refused && !open_or_closed(tracker) {
            all.refused_text(tracker)
        } else {
            all.error_text(why, tracker)
        };
        let said = line(said, look.c.destructive);
        rows.push(if refused {
            let again = outline(app, "issues/reconnect", "Connect it again").on_press(reconnect);
            strip(
                row()
                    .gap(12.0)
                    .items_center()
                    .child(said.grow(1.0).flex_basis(0.0).min_w(0.0))
                    .child(again),
            )
        } else {
            strip(said)
        });
    }
    let missing = list.missing().iter();
    rows.extend(missing.map(|why| strip(line(why.clone(), look.c.muted_foreground))));
    rows
}

/// What an empty list says, in the words of the question it answered.
fn empty_text(q: &IssueQuery) -> String {
    if q.text.is_some() {
        return "No issue matches that.".into();
    }
    let state = if q.settled { "closed" } else { "open" };
    let anywhere = is_plugin(q.tracker) || (q.tracker == IssueTracker::Gitlab && q.team_id.is_none());
    match q.scope {
        IssueScope::All if anywhere => format!("No {state} issues."),
        IssueScope::All => format!("No {state} issues in this repository."),
        IssueScope::Involved => format!("Nothing {state} involves you."),
        IssueScope::Created => format!("Nothing you filed is {state}."),
        IssueScope::Assigned if q.settled => "Nothing closed is assigned to you.".into(),
        IssueScope::Assigned => "Nothing assigned to you.".into(),
    }
}

/// One line of the list, so a long one builds only what is on screen.
enum Line {
    Reading,
    Empty(String),
    Head {
        side: Side,
        kind: IssueStateKind,
        name: &'static str,
        /// Blank for a group not read yet: a zero would be a claim.
        count: Option<usize>,
        open: bool,
    },
    Issue(Row, Side),
    Note(IssueStateKind, &'static str),
    More(IssueStateKind),
    Gap(IssueStateKind),
}

impl Line {
    fn key(&self) -> String {
        match self {
            Line::Reading => format!("{LIST}reading"),
            Line::Empty(_) => format!("{LIST}empty"),
            Line::Head { side, kind, .. } => format!("{LIST}head/{side:?}/{kind:?}"),
            Line::Issue(issue, side) => row_key(issue, *side),
            Line::Note(kind, _) => format!("{LIST}note/{kind:?}"),
            Line::More(kind) => format!("{LIST}more/{kind:?}"),
            Line::Gap(kind) => format!("{LIST}gap/{kind:?}"),
        }
    }
}

/// An issue just moved can be in both lists for one read.
pub fn row_key(issue: &Issue, side: Side) -> String {
    format!("{LIST}{side:?}/{}", issue.identifier)
}

/// What a group's fold is kept by. An issue just moved can put one in both lists.
fn fold(side: Side, name: &str) -> String {
    format!("{side:?}/{name}")
}

fn lines(state: &State, page: &Page) -> Vec<Line> {
    let (list, query) = (page.list(), page.query());
    let mut out = Vec::new();
    // Nothing else while the first read is out: finished work's headings alone
    // read as a workspace with nothing left to do.
    if !list.loaded() {
        return vec![Line::Reading];
    }
    let issues = list.issues();
    if issues.is_empty() && !list.loading() {
        out.push(Line::Empty(empty_text(query)));
    }
    if open_or_closed(query.tracker) {
        out.extend(issues.iter().map(|i| Line::Issue(i.clone(), Side::Open)));
        return out;
    }
    for (kind, name) in GROUPS {
        let own: Vec<_> = issues.iter().filter(|i| i.state.kind == kind).cloned().collect();
        if own.is_empty() {
            continue;
        }
        let open = state.folds.open(&fold(Side::Open, name), false);
        out.push(Line::Head {
            side: Side::Open,
            kind,
            name,
            count: Some(own.len()),
            open,
        });
        if open {
            out.extend(own.into_iter().map(|i| Line::Issue(i, Side::Open)));
        }
        out.push(Line::Gap(kind));
    }
    let settled = page.settled();
    let done = settled.issues();
    for (kind, name) in GROUPS.into_iter().filter(|(kind, _)| is_settled(*kind)) {
        let own: Vec<_> = done.iter().filter(|i| i.state.kind == kind).cloned().collect();
        let open = state.folds.open(&fold(Side::Settled, name), true);
        out.push(Line::Head {
            side: Side::Settled,
            kind,
            name,
            count: settled.loaded().then_some(own.len()),
            open,
        });
        if open {
            if settled.loading() && !settled.loaded() {
                out.push(Line::Note(kind, "Reading…"));
            } else if own.is_empty() {
                out.push(Line::Note(kind, "Nothing here."));
            }
            out.extend(own.into_iter().map(|i| Line::Issue(i, Side::Settled)));
            if settled.more() {
                out.push(Line::More(kind));
            }
        }
        if kind == IssueStateKind::Completed {
            out.push(Line::Gap(kind));
        }
    }
    out
}

fn list(app: &App, page: &Page) -> El {
    let scrolled = state(app).scrolled.clone();
    let lines: Rc<[Line]> = lines(state(app), page).into();
    let keys: Rc<[Line]> = lines.clone();
    let query = page.query().clone();
    let rows = col()
        .key("issues/rows")
        .w_full()
        .growth(GrowthSpec::default())
        // Other rows in their place show from where the list was, as in WebKit.
        .no_scroll_anchor()
        .virtual_rows(
            lines.len(),
            40.0,
            move |_: &App, i| Cow::Owned(keys[i].key()),
            move |app: &App, i| line(app, &query, &lines[i]),
        );
    let list = col()
        .key("issues/list")
        .grow(1.0)
        .flex_basis(0.0)
        .min_h(0.0)
        .w_full()
        .pr(state(app).gutter())
        .on_layout_tx(|app: &mut App, [_, _, w, _], _| app.part_mut::<State>().list_width = w)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |at| scrolled.set(at.offset[1]))
        .on_scroll_offset_state(|app: &mut App, at, tx| {
            let held = &mut app.part_mut::<State>().overflows;
            let over = at.max[1] > 0.5;
            if *held == over {
                tx.live_only();
            }
            *held = over;
        })
        .on_mount(|app: &mut App, tx: &mut Tx| {
            if let Some(y) = app.part_mut::<State>().back_to.take() {
                tx.scroll_to_y("issues/list", y);
            }
        })
        .child(rows);
    app.look().scroll_bar().fill_viewport(list)
}

fn line(app: &App, query: &IssueQuery, line: &Line) -> El {
    let look = app.look();
    let note = |said: &str, py: f32| col().w_full().px(12.0).py(py).child(empty(look, said));
    match line {
        Line::Reading => note("Reading…", 8.0),
        Line::Empty(said) => note(said, 16.0),
        Line::Note(_, said) => note(said, 8.0),
        Line::Gap(_) => el().h(6.0),
        Line::Issue(issue, side) => issue_row::issue_row(app, query, issue, *side),
        Line::Head {
            side,
            kind,
            name,
            count,
            open,
        } => {
            let (kind, name, count, open) = (*kind, *name, *count, *open);
            let (settled, own) = (*side == Side::Settled, fold(*side, name));
            let mark = state_icon(look, kind, None, None);
            group_header_marked(look, &line.key(), name, mark, count, open).on_press(move |app: &mut App| {
                app.part_mut::<State>().folds.toggle(&own);
                if settled && !open {
                    ui_issues::want_settled(app);
                }
            })
        }
        Line::More(_) => {
            let busy = data(app).page().is_some_and(|p| p.settled().loading_more());
            let mut more = Button::new(line.key())
                .label(format!("Load {ISSUE_PAGE} more"))
                .variant(Variant::Ghost)
                .size(Size::Sm)
                .muted()
                .disabled(busy);
            if busy {
                more = more.leading(spinner(12.0, look.c.muted_foreground));
            }
            let more = more
                .build(look)
                .on_press(|app: &mut App| ui_issues::load_more(app, true));
            row().px(2.0).child(more)
        }
    }
}

/// Never scrolls away: a page lands in every group at once, so it is asked for
/// by hand rather than by reaching the end.
fn foot(app: &App, page: &Page) -> Option<El> {
    let look = app.look();
    let c = &look.c;
    let list = page.list();
    let (shown, more) = (list.issues().len(), list.more());
    if !list.loaded() || !(more || shown > ISSUE_PAGE) {
        return None;
    }
    let ui = |s: String, ink| {
        text(s)
            .font(TextStyle {
                features: "'tnum' 1",
                ..type_::UI
            })
            .color(ink)
    };
    let said = if list.loading_more() {
        row()
            .items_center()
            .gap(8.0)
            .child(spinner(14.0, c.muted_foreground))
            .child(ui("Loading more".into(), c.muted_foreground))
    } else if let Some(why) = list.more_failed() {
        ui(data(app).plugins().error_text(why, page.tracker()), c.destructive).truncate()
    } else {
        let word = if more { "loaded" } else { "issues" };
        ui(format!("{shown} {word}"), c.muted_foreground)
    };
    let bar = row().h(43.0).shrink_by(0.0).items_center().gap(12.0).px(12.0);
    let button = (more && !list.loading_more()).then(|| {
        let label = if list.more_failed().is_some() {
            "Retry".to_string()
        } else {
            format!("Load {ISSUE_PAGE} more")
        };
        Button::new("issues/more")
            .label(label)
            .variant(Variant::Outline)
            .size(Size::Sm)
            .muted()
            .build(look)
            .shrink_by(0.0)
            .on_press(|app: &mut App| ui_issues::load_more(app, false))
    });
    let bar = bar.child(said.grow(1.0).flex_basis(0.0).min_w(0.0)).children(button);
    Some(col().shrink_by(0.0).child(divider(look)).child(bar))
}

/// ↑ and ↓ step the rows on screen and Return opens one: only from the page
/// itself or the list, so the search box, menus and the pane keep their own.
pub fn step(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = tx.mods();
    // Settings lies over the page and has the keys.
    if app.nav.settings_open() || app.menu.is_some() || mods.shift || mods.cmd || mods.alt || mods.ctrl {
        return false;
    }
    let focused = tx.focused().map(str::to_string);
    if focused.as_ref().is_some_and(|f| !f.starts_with(LIST)) {
        return false;
    }
    // Nor the screens drawn in the list's place, which hide the rows still held.
    let signed_in = page_tracker(app).is_some_and(|here| here.account.is_some() || here.reading);
    if !signed_in || data(app).page().is_none() {
        return false;
    }
    let down = match key.key {
        Key::Down => true,
        Key::Up => false,
        // A focused row answers Return itself.
        Key::Enter if focused.is_none() => {
            let cursor = state(app).cursor.clone();
            return match cursor {
                Some(issue) => {
                    pick(app, Some(issue), tx);
                    true
                }
                None => false,
            };
        }
        _ => return false,
    };
    let Some(page) = data(app).page() else { return false };
    let rows: Vec<(String, Row)> = lines(state(app), page)
        .into_iter()
        .filter_map(|l| match l {
            Line::Issue(issue, side) => Some((row_key(&issue, side), issue)),
            _ => None,
        })
        .collect();
    if rows.is_empty() {
        return false;
    }
    // From the focused row where there is one, so a row tabbed to steps on from itself.
    let inside = |key: &str| {
        let rest = focused.as_deref().and_then(|f| f.strip_prefix(key));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let cursor = state(app).cursor.as_ref().map(|i| &i.identifier);
    let at = rows
        .iter()
        .position(|(key, _)| inside(key))
        .or_else(|| rows.iter().position(|(_, i)| Some(&i.identifier) == cursor));
    let next = match (at, down) {
        (None, true) => 0,
        (None, false) => rows.len() - 1,
        (Some(at), true) => (at + 1).min(rows.len() - 1),
        (Some(at), false) => at.saturating_sub(1),
    };
    let (key, issue) = &rows[next];
    // Focus follows, so Return opens this row and not the one clicked last.
    tx.scroll_into_view(key.clone());
    tx.focus_when_shown(key.clone(), true);
    let issue = issue.to_ref();
    // An open pane follows the selection; a shut one waits for Return.
    if data(app).picked().is_some() {
        pick(app, Some(issue), tx);
    } else {
        app.part_mut::<State>().cursor = Some(issue);
    }
    true
}
