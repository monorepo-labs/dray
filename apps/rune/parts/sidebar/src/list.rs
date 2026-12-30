//! The task list and what sits over it: search and the two toggles.

use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use rune::{
    El, Icon, KeyEvent, Mods, ScrollPos, ScrollSpec, Side, Span, TextEdit, Tx, col, el, icon, row, text, text_input,
};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, TRANSITION, Variant, grow};
use ui_base::store::Read;
use ui_base::store::order::Stage;
use ui_base::theme::ScrollBar;
use ui_base::{Action, App, DigitRow, Page, Shortcut, chord, faces, fade, keycaps, pressed, radius, type_};

use crate::marks::working_under;
use crate::row::{Spot, TITLE, draft, draft_key, facts, offline, row_key, session};
use crate::runs::{Run, count, drafts_shown, query, runs, settled_shown, step, task_runs, window};
use crate::scope::{LOCAL, Scope, server_of, sole_server};
use crate::{State, current, filter, keycap, keycap_fill, open_draft, state, watch};

/// Rows the settled list opens at, and how many more each time its end is near.
const STEP: usize = 40;
const NEAR: f32 = 240.0;
/// The width of the buttons at the header's end.
pub const TOOLS: f32 = 76.0;
/// How long a walk pauses before the rows either side are, so a held chord
/// doesn't read everything it passes.
const PAUSE: Duration = Duration::from_millis(150);

/// How far the settled list has been opened, for the view it was opened in.
#[derive(Default)]
pub struct Window {
    view: u64,
    more: usize,
}

/// What the list is showing, whatever is in it. Another view starts at the top.
fn view(app: &App) -> u64 {
    let scope = Scope::of(app);
    let mut hash = std::hash::DefaultHasher::new();
    // The drafts are not named: React keeps the list where it is under them.
    (settled_shown(app), query(app), scope.space, scope.filter).hash(&mut hash);
    hash.finish()
}

fn limit(app: &App) -> usize {
    let held = &state(app).window;
    let more = if held.view == view(app) { held.more } else { 0 };
    STEP * (1 + more)
}

fn widen(app: &mut App, limit: usize) {
    let view = view(app);
    app.part_mut::<State>().window = Window {
        view,
        more: limit.div_ceil(STEP).saturating_sub(1),
    };
}

/// The project filter and the list's buttons.
pub fn header(app: &App) -> Option<El> {
    let scope = Scope::of(app);
    if !filter::shown(app, &scope) {
        return None;
    }
    let look = app.look();
    let tool = |key: &str, name: &str, icon: &'static Icon| {
        Button::new(key)
            .name(name)
            .icon(icon)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .muted()
            .build(look)
    };
    // The glyph names where a press goes, so it moves with the press and not
    // with the rows, which land after it.
    let toggle = |key: &str, on: bool, name: &str, glyph| {
        let (name, glyph) = if on {
            ("Show active", &lucide::UNDO2)
        } else {
            (name, glyph)
        };
        tool(key, name, glyph)
            .help(name)
            .help_side(Side::Bottom)
            .help_delay(0.7)
    };
    let search = tool("list/search", "Search", &lucide::SEARCH)
        .checked(state(app).search.is_some())
        // A press that took the field's focus would shut an empty search, and then open it again.
        .preserve_focus_on_press(true)
        .on_press(|app: &mut App, tx: &mut Tx| match state(app).search {
            Some(_) => close_search(app),
            None => open_search(app, tx),
        });
    let drafts = toggle(
        "list/drafts",
        state(app).drafts_shown,
        "Show drafts",
        &lucide::CIRCLE_DASHED,
    )
    .on_press(toggle_drafts);
    let settled =
        toggle("list/settled", app.nav.settled, "Show settled", &lucide::CHECK_CHECK).on_press(toggle_settled);
    let tools = row().w(TOOLS).pt(4.0).gap(2.0).children([search, drafts, settled]);
    let band = filter::band(app, &scope);
    let header = row()
        .key("header")
        .pt(16.0)
        .pl(12.0)
        .pr(8.0)
        .items_start()
        .instant_changes();
    Some(header.child(band).child(tools))
}

fn toggle_settled(app: &mut App, tx: &mut Tx) {
    if std::mem::take(&mut app.part_mut::<State>().drafts_shown) {
        app.nav.settled = true;
        leave_draft(app, tx);
    } else {
        app.nav.settled = !app.nav.settled;
    }
    if app.nav.settled {
        app.read(Read::Settled);
    }
    watch::follow(app);
    show_open(app, tx);
}

fn toggle_drafts(app: &mut App, tx: &mut Tx) {
    let show = !state(app).drafts_shown;
    show_drafts(app, show, tx);
}

/// Puts the drafts up in place of the tasks, or takes them down.
pub fn show_drafts(app: &mut App, show: bool, tx: &mut Tx) {
    app.part_mut::<State>().drafts_shown = show;
    if show {
        app.nav.settled = false;
    } else {
        leave_draft(app, tx);
    }
    watch::follow(app);
    show_open(app, tx);
}

/// The composer goes back to a new task, once the draft in it has no row on screen.
fn leave_draft(app: &mut App, tx: &mut Tx) {
    if open_draft(app).is_some() {
        app.act(Action::Go(Page::NewTask), tx);
    }
}

/// Brings the row the reader is on into sight, once the list or the page over it has changed.
pub fn show_open(app: &mut App, tx: &mut Tx) {
    if drafts_shown(app) {
        if let Some(id) = open_draft(app) {
            tx.scroll_into_view(draft_key(id));
        }
    } else if let Some(id) = current(app).map(String::from) {
        reveal(app, &id, tx);
    }
}

/// Escape, where nothing else took it: out of drafts, else out of settled.
pub fn back(app: &mut App, tx: &mut Tx) -> bool {
    if state(app).drafts_shown {
        toggle_drafts(app, tx);
    } else if app.nav.settled {
        toggle_settled(app, tx);
    } else {
        return false;
    }
    true
}

/// Opens the search with what it holds selected, and the sidebar with it.
pub fn open_search(app: &mut App, tx: &mut Tx) {
    if app.sidebar_width().is_none() {
        app.prefs.set("ade.sidebarCollapsed", false);
    }
    // The rail has no field, so a search opens it out for as long as it is up.
    app.unfolded = true;
    let state = app.part_mut::<State>();
    state.folding = false;
    let edit = state.search.get_or_insert_with(|| TextEdit::new(""));
    (edit.anchor, edit.focus) = (0, edit.text.len());
    tx.focus_when_shown("list/query", false);
}

/// Shuts it and drops the query, which would go on hiding rows with nothing saying why.
pub fn close_search(app: &mut App) {
    app.unfolded = false;
    let state = app.part_mut::<State>();
    state.search = None;
    (state.search_focused, state.folding) = (false, false);
}

/// The pointer was let go, which an emptied search may be waiting for.
pub fn fold_search(app: &mut App) {
    let state = app.part_mut::<State>();
    state.released = Some(Instant::now());
    if state.folding {
        close_search(app);
    }
}

/// How long after a release a blur still counts as that click's.
const CLICK: Duration = Duration::from_millis(100);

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
        .on_focus_change(|app: &mut App, on: bool, _: &mut Tx| {
            let state = app.part_mut::<State>();
            state.search_focused = on;
            // Only where there is nothing to lose: a click elsewhere is no request to drop a query.
            state.folding = !on && state.search.as_ref().is_some_and(|e| e.text.is_empty());
            // A quick click is over before the blur it caused is heard. What it pressed is
            // told after this, and would be gone by then: folding waits for that.
            if state.folding && state.released.is_some_and(|at| at.elapsed() < CLICK) {
                app.after(Duration::ZERO, |app, _| fold_search(app));
            }
        })
        .on_escape(|app: &mut App, _: &mut Tx| close_search(app));
    // Said only while it would do something.
    let esc = (state(app).search_focused && !edit.text.is_empty()).then(|| keycap(look, "Esc"));
    let field = row().h(28.0).px(7.0).gap(4.0).items_center().child(field).children(esc);
    Some(col().key("search").px(8.0).instant_changes().child(field))
}

/// The runs on screen, and whether the settled list holds more than it draws.
pub fn limited(app: &App) -> (Vec<Run<'_>>, bool) {
    let runs = runs(app);
    let more = settled_shown(app) && count(&runs) > limit(app);
    (if more { window(runs, limit(app)) } else { runs }, more)
}

/// What the rows scroll in, wide or as the rail. The settled list opens further
/// as its end comes near.
pub fn scrolled(app: &App, more: bool) -> El {
    let list = col()
        .key(format!("list/{:x}", view(app)))
        .instant_changes()
        .scroll(ScrollSpec::default())
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .px(8.0)
        .pb(12.0)
        .gap(1.0);
    if !more {
        return list;
    }
    // Told of a new size too, so a list that does not fill its room still opens.
    list.on_scroll_offset_state(|app: &mut App, at: ScrollPos, _: &mut Tx| {
        if at.max[1] - at.offset[1] < NEAR {
            let next = limit(app) + STEP;
            widen(app, next);
        }
    })
}

pub fn list(app: &App) -> El {
    let working = working_under(&app.store);
    let (runs, more) = limited(app);
    let (settled, rows) = (settled_shown(app), count(&runs));
    let mut list = scrolled(app, more);
    // Put on last: what it answers is the box round the list, not the list.
    let bar = |list: El| list.scroll_bar_styled(app.look().scroll_bar_overlay());
    if runs.is_empty() {
        return bar(list.children(empty(app)));
    }
    let scope = Scope::of(app);
    for (i, run) in runs.iter().enumerate() {
        if i > 0 {
            // Held, or the breaks close up as soon as the list is longer than its room.
            list = list.child(el().key(format!("gap/{}", run.key())).h(16.0));
        }
        let heading = match run {
            Run::Pinned(_) => Some(plain(app, "Pinned".into())),
            Run::Split(id, _) => Some(plain(app, format!("Group {id}"))),
            // Under a filter the label above already names the one project here.
            _ => run
                .project()
                .filter(|_| scope.filter.is_none())
                .map(|path| heading(app, &scope, path)),
        };
        let spot = Spot {
            settled,
            aside: matches!(run, Run::Stage(Stage::Aside, _)),
        };
        list = list
            .children(heading)
            .children(run.rows().iter().map(|r| session(app, facts(app, r, &working, spot))))
            .children(run.drafts().iter().map(|d| draft(app, d)));
    }
    if !drafts_shown(app) && rows > 1 && !more {
        list = list.children(hints(app, settled));
    }
    bar(list)
}

/// What an empty list says. A filtered one is a different fact from an empty
/// app: "No tasks yet" over a filter reads as work lost.
fn empty(app: &App) -> Option<El> {
    let query = query(app);
    let landed = drafts_shown(app) || settled_shown(app) || app.store.listed;
    let scope = Scope::of(app);
    if !landed || (!filter::shown(app, &scope) && query.is_empty()) {
        return None;
    }
    let (some, none) = match (drafts_shown(app), settled_shown(app)) {
        (true, _) => ("drafts", "No drafts"),
        (_, true) => ("tasks", "Nothing settled"),
        _ => ("tasks", "No tasks"),
    };
    let note = if !query.is_empty() {
        format!("No {some} matching \"{query}\".")
    } else if scope.filter.is_some() {
        format!("{none} in this project.")
    } else if let Some(space) = &scope.space {
        format!("{none} in {space}.")
    } else {
        format!("{none} yet.")
    };
    let note = text(note).font(type_::UI).color(app.look().c.muted_foreground).wrap();
    Some(col().px(8.0).py(24.0).child(note))
}

/// A heading over a set that spans projects, so there is nowhere for a click to go.
fn plain(app: &App, name: String) -> El {
    let ink = fade(app.look().c.muted_foreground, 0.7);
    let words = text(name.clone()).font(type_::UI).color(ink).truncate();
    row()
        .key(format!("heading/{name}"))
        .min_h(24.0)
        .pl(8.0)
        .pr(2.0)
        .items_center()
        .child(words)
}

/// A project's heading, which starts a task there. It stands for every checkout
/// of it: it names a machine only where there is one to name, and dims only once
/// all of them are gone.
fn heading(app: &App, scope: &Scope, path: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let held = scope.checkouts(path);
    let server = match held.is_empty() {
        true => Some(server_of(path)),
        false => sole_server(&held),
    };
    let server = server.filter(|s| *s != LOCAL);
    let server = server.map(|s| app.store.machines.get(s).map_or(s, String::as_str));
    let gone = match held.is_empty() {
        true => offline(app, path).is_some(),
        false => held.iter().all(|p| offline(app, &p.path).is_some()),
    };
    let name = scope.name(path);
    let muted = |share: f32| fade(c.muted_foreground, share);
    let words = |s: String, share: f32| text(s).font(type_::UI).color(muted(share));
    let hover = fade(c.foreground, 0.75);
    let suffix = server.map(|s| format!("-{s}")).unwrap_or_default();
    let label = words(format!("{name}{suffix}"), 0.7)
        .group_color(hover)
        .group_motion(TRANSITION, TRANSITION);
    // One text, so a long name and its machine are cut as one.
    let tail = Span::new(name.len(), name.len() + suffix.len()).color(muted(0.4));
    let label = label.spans(vec![tail]).truncate().min_w(0.0).shrink();
    let mark = gone.then(|| words("disconnected".into(), 0.6).ml(8.0));
    let plus = icon(&lucide::PLUS, 14.0)
        .color(hover)
        .group_opacity(0.0, 1.0)
        .group_motion(TRANSITION, TRANSITION);
    let to = path.to_string();
    let e = row()
        .key(format!("heading/{path}"))
        .role("button")
        .label(format!("New task in {name}"))
        .min_h(24.0)
        .w_full()
        .pl(8.0)
        .pr(2.0)
        .items_center()
        .cursor(rune::Cursor::Pointer)
        .hover_group_pointer()
        .opacity(if gone { 0.5 } else { 1.0 })
        .child(label)
        .children(mark)
        .child(grow())
        .child(plus)
        .press_on_return()
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::NewTaskIn(to.clone()), tx));
    ui_base::kit::focus_ring(look, e)
}

/// The keys that move between tasks, as the list's last row: read once, then
/// scrolled off by enough tasks.
fn hints(app: &App, settled: bool) -> Vec<El> {
    let muted = app.look().c.muted_foreground;
    let line = || row().min_h(28.0).pl(8.0).pr(2.0).items_center();
    let words = |s: &str, ink| {
        let words = text(s).font(type_::UI).color(ink).wrap();
        col().grow(1.0).min_w(0.0).child(words)
    };
    let selected = app.nav.page == Page::Task && app.nav.session.is_some();
    // With nothing selected both arrows land on the newest, so there is one to offer.
    let both = [Shortcut::SessionPrev, Shortcut::SessionNext];
    let steps = if selected { &both[..] } else { &both[1..] };
    let digits = app.digit_mods(DigitRow::SessionJump).caps();
    let digits = digits.into_iter().chain(["1–0"]).map(|cap| vec![cap.to_string()]);
    let mut out = vec![
        line()
            .child(caps(app, steps))
            .child(grow())
            .child(cap_group(app, &digits.collect::<Vec<_>>())),
    ];
    if settled {
        return out;
    }
    if crate::runs::has_splits(app) {
        out.push(
            line()
                .child(words("Switch groups", fade(muted, 0.6)))
                .child(caps(app, &[Shortcut::GroupPrev, Shortcut::GroupNext])),
        );
    }
    let learned = app.prefs.bool("ade.splitLearned").unwrap_or(false);
    if selected && !learned {
        out.push(line().child(words("Drag a task onto the chat to open in split view", muted)));
    }
    out
}

/// One hint for several shortcuts. Two that share their modifiers fold into one
/// (`⌘ Shift ↑↓`); two that don't are drawn whole, a slash between.
fn caps(app: &App, shortcuts: &[Shortcut]) -> El {
    let all: Vec<Vec<String>> = shortcuts
        .iter()
        .map(|s| keycaps(app, *s))
        .filter(|caps| !caps.is_empty())
        .collect();
    let mods = |caps: &Vec<String>| caps[..caps.len() - 1].to_vec();
    let shared = all.iter().all(|caps| mods(caps) == mods(&all[0]));
    if let Some(first) = all.first().filter(|_| shared) {
        let mut folded: Vec<Vec<String>> = mods(first).into_iter().map(|m| vec![m]).collect();
        folded.push(all.iter().filter_map(|caps| caps.last().cloned()).collect());
        return cap_group(app, &folded);
    }
    let slash = || text("/").font(type_::UI).color(app.look().c.muted_foreground);
    let mut out = row().gap(4.0).items_center();
    for (i, caps) in all.into_iter().enumerate() {
        out = out.children((i > 0).then(slash));
        out = out.child(cap_group(app, &caps.into_iter().map(|c| vec![c]).collect::<Vec<_>>()));
    }
    out
}

/// Keycaps held back from the kit's: in a hint they are the row, and at full
/// strength would be the loudest thing in the list.
fn cap_group(app: &App, caps: &[Vec<String>]) -> El {
    let c = &app.look().c;
    let ink = fade(c.muted_foreground, 0.6);
    let glyph = |key: &String| {
        let arrow: Option<&'static Icon> = match key.as_str() {
            "↑" => Some(&lucide::ARROW_UP),
            "↓" => Some(&lucide::ARROW_DOWN),
            "←" => Some(&lucide::ARROW_LEFT),
            "→" => Some(&lucide::ARROW_RIGHT),
            _ => None,
        };
        match arrow {
            Some(arrow) => icon(arrow, 12.0).color(ink),
            None => text(key).font(type_::medium(type_::XS)).color(ink),
        }
    };
    let cap = |keys: &Vec<String>| {
        row()
            .h(20.0)
            .min_w(20.0)
            .px(4.0)
            .gap(4.0)
            .center()
            .radius(radius::SM)
            .fill(keycap_fill(app.look(), 0.4))
            .children(keys.iter().map(glyph))
    };
    row().gap(4.0).children(caps.iter().map(cap))
}

/// What the chords and the digits walk: the bots' chats, then the list whole.
/// The history is walked alone, its chats being no part of it.
pub fn ordered(app: &App) -> Vec<String> {
    let bots = if settled_shown(app) {
        Vec::new()
    } else {
        app.bots_here()
    };
    let chats = bots.iter().filter_map(|b| app.store.bot_session(b));
    let runs = runs(app);
    let rows = runs.iter().flat_map(Run::rows).map(|r| r.item);
    chats.chain(rows).map(|i| i.session_id.clone()).collect()
}

/// Steps `delta` rows, through the drafts while those are up.
pub fn walk(app: &mut App, delta: isize, tx: &mut Tx) {
    if drafts_shown(app) {
        let runs = runs(app);
        let ids: Vec<String> = runs.iter().flat_map(Run::drafts).map(|d| d.id.clone()).collect();
        let at = ids.iter().position(|id| open_draft(app) == Some(id));
        if let Some(next) = step(at, ids.len(), delta) {
            app.act(Action::OpenDraft(ids[next].clone()), tx);
        }
        return;
    }
    let ids = ordered(app);
    let at = ids.iter().position(|id| current(app) == Some(id));
    let Some(next) = step(at, ids.len(), delta) else { return };
    let id = ids[next].clone();
    let walk = app.part_mut::<State>();
    (walk.stepped, walk.ready) = (Some(id.clone()), false);
    go(app, &id, tx);
    app.after(PAUSE, move |app, _| {
        if state(app).stepped.as_ref() == Some(&id) && current(app) == Some(&id) {
            around(app, &[1, 2, -1, -2]);
        }
    });
}

/// Steps `delta` runs, onto the first row of each. The drafts are none, so from
/// there it goes back to the tasks they stand in for.
pub fn walk_runs(app: &mut App, delta: isize, tx: &mut Tx) {
    let runs = task_runs(app);
    let on = current(app);
    let holds = |r: &Run| r.rows().iter().any(|r| on == Some(&r.item.session_id));
    let next = step(runs.iter().position(holds), runs.len(), delta);
    let id = next.map(|n| runs[n].rows()[0].item.session_id.clone());
    if let Some(id) = id {
        go(app, &id, tx);
    }
}

/// Goes to a task by key. One the reader is on only loses the page over it:
/// opening it again would clear an unread mark they just put there.
pub fn go(app: &mut App, id: &str, tx: &mut Tx) {
    let to = match current(app) == Some(id) {
        true => Action::Go(Page::Task),
        false => Action::Open(id.into()),
    };
    app.act(to, tx);
}

/// Brings a task's row into sight, opening the settled list far enough to draw it.
pub fn reveal(app: &mut App, id: &str, tx: &mut Tx) {
    if settled_shown(app) {
        let runs = runs(app);
        let mut rows = runs.iter().flat_map(Run::rows);
        let at = rows.position(|r| r.item.session_id == id);
        if let Some(at) = at.filter(|at| *at >= limit(app)) {
            widen(app, at + 1);
        }
    }
    tx.scroll_into_view(row_key(id));
}

/// Has the rows these steps would land on held ready.
fn around(app: &mut App, steps: &[isize]) {
    let ids = ordered(app);
    let at = ids.iter().position(|id| current(app) == Some(id));
    let steps = if at.is_some() { steps } else { &[1] };
    let near = steps.iter().filter_map(|d| step(at, ids.len(), *d));
    let near: Vec<String> = near.filter(|n| Some(*n) != at).map(|n| ids[n].clone()).collect();
    app.chats(|store| store.set_neighbours(&near));
}

/// The reader opens `to` some other way than by stepping, so the rows either
/// side of the last step are let go.
pub fn left_walk(app: &mut App, to: Option<&str>) {
    let state = app.part_mut::<State>();
    if state.stepped.is_some() && state.stepped.as_deref() != to {
        state.stepped = None;
        app.chats(|store| store.set_neighbours(&[]));
    }
}

/// Whether the modifiers held are exactly a step chord's.
fn chord_held(app: &App, held: Mods) -> bool {
    [Shortcut::SessionPrev, Shortcut::SessionNext].into_iter().any(|s| {
        chord(app, s).is_some_and(|c| {
            let own = [c.meta, c.shift, c.alt];
            own.contains(&true) && own == [held.cmd, held.shift, held.alt]
        })
    })
}

/// Any other key under the step chords' modifiers was not a walk.
pub fn other_key(app: &mut App, key: &KeyEvent, tx: &Tx) {
    let steps = pressed(app, Shortcut::SessionPrev, key, tx) || pressed(app, Shortcut::SessionNext, key, tx);
    if steps || !chord_held(app, key.mods) {
        return;
    }
    let state = app.part_mut::<State>();
    if std::mem::take(&mut state.ready) | state.stepped.take().is_some() {
        app.chats(|store| store.drop_neighbours());
    }
}

/// Holding the step chords' modifiers is the reader about to walk, so the rows
/// one press away are read before the first arrow.
pub fn arm(app: &mut App, held: Mods) {
    let was = std::mem::replace(&mut app.part_mut::<State>().mods, held);
    // Letting go of a third key leaves the chord held too, and says nothing of walking.
    let down = |m: Mods| [m.cmd, m.shift, m.alt].iter().filter(|on| **on).count();
    if down(held) <= down(was) {
        if down(held) < down(was) && std::mem::take(&mut app.part_mut::<State>().ready) {
            app.chats(|store| store.set_neighbours(&[]));
        }
        return;
    }
    let walking = state(app).stepped.is_some() && state(app).stepped.as_deref() == current(app);
    if chord_held(app, held) && !walking && !drafts_shown(app) {
        app.part_mut::<State>().ready = true;
        around(app, &[1, -1]);
    }
}

/// The branch this build was made on.
pub fn checkout() -> String {
    let mut dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let head = loop {
        let git = dir.join(".git");
        if git.is_dir() {
            break Some(git.join("HEAD"));
        }
        if let Ok(link) = std::fs::read_to_string(&git) {
            break link
                .trim()
                .strip_prefix("gitdir: ")
                .map(|tree| dir.join(tree).join("HEAD"));
        }
        match dir.parent() {
            Some(up) => dir = up,
            None => break None,
        }
    };
    let head = head
        .and_then(|head| std::fs::read_to_string(head).ok())
        .unwrap_or_default();
    let head = head.trim();
    head.strip_prefix("ref: refs/heads/").unwrap_or_default().into()
}

/// Stripped after the test for `main`, or a tree named `main` would read as no branch.
fn badge(branch: &str) -> String {
    match branch {
        "" | "main" => "Dev".into(),
        branch => format!("Dev · {}", branch.strip_prefix("worktree-").unwrap_or(branch)),
    }
}

/// Where a dev build keeps how it paints faces.
const FINISH: &str = "dray.dev.faceFinish";

/// Paints faces as this build was last told to.
pub fn read_finish(app: &App) {
    if app.prefs.str(FINISH) == Some("flat") {
        faces::set_finish(faces::Finish::Flat);
    }
}

fn switch_finish(app: &mut App) {
    let (next, name) = match faces::finish() {
        faces::Finish::Gradient => (faces::Finish::Flat, "flat"),
        faces::Finish::Flat => (faces::Finish::Gradient, "gradient"),
    };
    faces::set_finish(next);
    app.prefs.set(FINISH, name);
}

/// Says a dev build is one, and which checkout it runs. Beside it, a switch for
/// the bots' faces, so a look can be judged before anyone picks one.
pub fn dev_badge(app: &App) -> Option<El> {
    let branch = state(app).dev.as_ref()?;
    let style = rune::TextStyle {
        size: 10.0,
        line_height: 10.0,
        ..type_::CODE
    };
    let ink = fade(app.look().c.muted_foreground, 0.6);
    let words = text(badge(branch)).font(style).color(ink).truncate();
    let words = words.help(branch.clone()).help_delay(TITLE);
    let finish = match faces::finish() {
        faces::Finish::Gradient => "gradient",
        faces::Finish::Flat => "flat",
    };
    let name = format!("Faces: {finish}");
    let lit = app.look().c.muted_foreground;
    let faces = text(name.clone()).font(style).color(ink);
    let faces = row()
        .key("dev/faces")
        .role("button")
        .label(name)
        .hover_group_pointer()
        .cursor(rune::Cursor::Pointer)
        .child(faces.group_color(lit))
        // `underline-offset-2`, on hover alone.
        .child(
            el().h(1.0)
                .fill(lit)
                .pin(Some(0.0), None, Some(0.0), Some(-1.0))
                .group_opacity(0.0, 1.0),
        )
        .on_press(|app: &mut App, _: &mut Tx| switch_finish(app));
    let line = row().key("dev").px(14.0).pb(8.0).gap(8.0).items_center();
    Some(line.child(words).child(ui_base::kit::outline(app.look(), faces)))
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime};
    use ui_base::fixture;

    use super::*;
    use ui_base::json;
    use ui_base::store::fixture::session_json;

    fn app(settled: usize) -> App {
        static PARTS: &[&dyn ui_base::Part] = &[&crate::Sidebar];
        let mut app = App::with_parts(PARTS);
        let stamp = |n: usize| format!("2026-01-01T00:{:02}:{:02}Z", 59 - n / 60, 59 - n % 60);
        let row = |n: usize| session_json(&format!("s{n}"), "Fix it", &stamp(n), json!({ "archived": true }));
        app.store.land_settled((0..settled).map(row).collect());
        app.nav.settled = true;
        app
    }

    #[test]
    fn walking_past_the_settled_window_opens_it_by_whole_steps() {
        let mut app = app(200);
        assert_eq!(limit(&app), 40);
        reveal(&mut app, "s39", &mut Tx::default());
        assert_eq!(limit(&app), 40);
        reveal(&mut app, "s40", &mut Tx::default());
        assert_eq!(limit(&app), 80);
        reveal(&mut app, "s159", &mut Tx::default());
        assert_eq!(limit(&app), 160);
    }

    #[test]
    fn another_view_starts_at_the_first_step() {
        let mut app = app(200);
        widen(&mut app, 120);
        assert_eq!(limit(&app), 120);
        app.part_mut::<State>().search = Some(TextEdit::new("fix"));
        assert_eq!(limit(&app), 40);
    }

    #[test]
    fn drafts_and_settled_each_turn_the_other_off_and_escape_leaves_either() {
        let mut app = app(1);
        toggle_drafts(&mut app, &mut Tx::default());
        assert!(drafts_shown(&app) && !app.nav.settled);
        toggle_settled(&mut app, &mut Tx::default());
        assert!(!drafts_shown(&app) && settled_shown(&app));
        assert!(back(&mut app, &mut Tx::default()));
        assert!(!app.nav.settled);
        toggle_drafts(&mut app, &mut Tx::default());
        assert!(back(&mut app, &mut Tx::default()));
        assert!(!drafts_shown(&app));
        assert!(!back(&mut app, &mut Tx::default()));
    }

    #[test]
    fn a_dev_build_names_its_worktree() {
        assert_eq!(badge("worktree-brisk-kite"), "Dev · brisk-kite");
        assert_eq!(badge("fix/x"), "Dev · fix/x");
        assert_eq!(badge("main"), "Dev");
        assert_eq!(badge(""), "Dev");
    }

    /// Every task there is opens onto an empty chat.
    fn transcripts(app: &mut App) {
        app.answer_with(&["get_session_by_id", "mark_session_read"], |cmd, args| {
            let id = args["sessionId"].as_str().unwrap_or_default();
            let mut read = session_json(id, id, "2026-01-01T00:00:00Z", json!({}));
            read["events"] = json!([]);
            Ok(if cmd == "mark_session_read" { json!(null) } else { read })
        });
    }

    #[test]
    fn a_group_chord_leaves_the_drafts_for_the_first_task() {
        let mut app = App::with_parts(&[&crate::Sidebar]);
        transcripts(&mut app);
        app.store.sessions = vec![ui_base::store::fixture::session("a", "One", "2026-01-01T00:00:00Z")];
        app.act(Action::Go(Page::NewTask), &mut Tx::default());
        app.part_mut::<State>().drafts_shown = true;
        walk_runs(&mut app, 1, &mut Tx::default());
        assert_eq!(app.nav.session.as_deref(), Some("a"));
        assert!(drafts_shown(&app), "the view stays, as in React");
    }

    #[test]
    fn holding_the_step_chords_modifiers_reads_the_rows_either_side() {
        let mut app = App::with_parts(&[&crate::Sidebar]);
        transcripts(&mut app);
        app.store.sessions = [("a", 4), ("b", 3), ("c", 2), ("d", 1)]
            .map(|(id, h)| ui_base::store::fixture::session(id, id, &format!("2026-01-01T0{h}:00:00Z")))
            .into();
        (app.nav.session, app.nav.page) = (Some("b".into()), Page::Task);
        let held = Mods {
            cmd: true,
            shift: true,
            ..Mods::default()
        };
        arm(
            &mut app,
            Mods {
                cmd: true,
                ..Mods::default()
            },
        );
        assert!(!state(&app).ready);
        arm(&mut app, held);
        assert!(state(&app).ready);
        let mut read: Vec<_> = app.store.chats.keys().filter(|id| *id != "b").cloned().collect();
        read.sort();
        assert_eq!(read, ["a", "c"]);
        let key = |key| KeyEvent { key, mods: held };
        other_key(&mut app, &key(rune::Key::Down), &Tx::default());
        assert!(state(&app).ready, "that is the step");
        other_key(&mut app, &key(rune::Key::Escape), &Tx::default());
        assert!(!state(&app).ready, "that was another chord");
    }

    #[test]
    fn a_step_onto_the_task_already_open_keeps_its_unread_mark() {
        let mut app = App::with_parts(&[&crate::Sidebar]);
        transcripts(&mut app);
        app.store.sessions = vec![ui_base::store::fixture::session("a", "One", "2026-01-01T00:00:00Z")];
        app.open("a");
        app.chats(|store| store.mark_unread("a"));
        app.nav.page = Page::Issues;
        for step in [walk, walk_runs] {
            step(&mut app, -1, &mut Tx::default());
            assert_eq!(app.nav.page, Page::Task);
            assert!(app.store.unread("a"));
        }
        app.open("a");
        assert!(!app.store.unread("a"));
    }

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

    #[test]
    fn the_rows_start_under_the_header_however_tall_the_window() {
        let draw = |app: &App, _: &mut Cx<App>| crate::sidebar(app);
        let first = |rows: usize, height: f32| {
            let mut rt = Runtime::new(app(rows), draw, (240.0, height), Env::new(true, 1.0));
            rt.frame(0.0);
            let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("row/s0"));
            row.expect("drawn").rect
        };
        let at = first(1, 400.0);
        assert_eq!((at[0], at[2]), (8.0, 224.0));
        for (rows, height) in [(1, 1080.0), (39, 400.0), (39, 1080.0)] {
            assert_eq!(first(rows, height), at, "{rows} rows in {height}");
        }
    }

    /// Each view's list is an element of its own, and would fade out over the next.
    #[test]
    fn another_view_takes_the_lists_place_at_once() {
        for rail in [false, true] {
            let mut app = app(1);
            if rail {
                app.prefs.set("ade.sidebarWidth", 56.0);
            }
            let draw = |app: &App, _: &mut Cx<App>| crate::sidebar(app);
            let mut rt = Runtime::new(app, draw, (240.0, 400.0), Env::new(true, 1.0));
            rt.frame(0.0);
            let row = "row/s0";
            let drawn = |rt: &Runtime<App>| rt.elements().iter().any(|e| e.key.as_deref() == Some(row));
            assert!(drawn(&rt));
            rt.update(toggle_settled);
            rt.frame(0.0);
            assert!(!drawn(&rt) && !rt.animating(), "rail {rail}");
        }
    }

    #[test]
    fn the_faces_switch_is_kept_for_the_next_run() {
        let mut app = app(1);
        switch_finish(&mut app);
        assert_eq!(app.prefs.str(FINISH), Some("flat"));
        faces::set_finish(faces::Finish::Gradient);
        read_finish(&app);
        assert_eq!(faces::finish(), faces::Finish::Flat);
        switch_finish(&mut app);
        assert_eq!(app.prefs.str(FINISH), Some("gradient"));
        assert_eq!(faces::finish(), faces::Finish::Gradient);
    }
}
