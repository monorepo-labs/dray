//! The project filter and the space in force: what narrows the list, and the
//! steps between them (`ProjectFilter`, `useFlash`, `App.tsx`'s
//! `changeProjectFilter` and `changeSpace`).

use std::collections::HashMap;
use std::time::Duration;

use rune::{Align, El, Key, KeyEvent, Side, TextStyle, Tx, col, icon, row, text};
use ui_base::icons::hero;
use ui_base::kit::{Entry, Item, Menu, SHADOW_XS, TRANSITION, kbd, popover_surface, shadows};
use ui_base::{Action, App, Page, Shortcut, fade, keycaps, radius, type_};

use crate::hover::{self, PROJECTS, SPACES};
use crate::scope::{self, Scope};
use crate::swipe::{HAS_SWIPE, Swipe};
use crate::{bots, dots, state, watch};

/// Projects, All aside, before the filter is a menu too.
const PROJECT_MENU_FROM: usize = 3;
/// A run of steps opens one session, once it stops.
const SETTLE: Duration = Duration::from_millis(150);
/// How long the filter is rested on before it says its chords. It names itself
/// on its face, so passing over it to the list should put no chip on screen.
const TIP: Duration = Duration::from_millis(400);
const FLASH: Duration = Duration::from_millis(1200);
const REVEAL: rune::Anim = rune::Anim::new(rune::Curve::tween(0.15, rune::Easing::cubic(0.4, 0.0, 0.2, 1.0)));

pub const BAND: &str = "filter/band";
pub const SPACE_BAND: &str = "spaces/band";

/// What was open the last time a filter was up. A bot by its id: one with no
/// chat yet has no session to name, and a switch of agent moves its chat.
#[derive(Clone, Debug, PartialEq)]
enum Pick {
    Bot(String),
    Session(String),
}

/// The page, session and bot on screen.
type Spot = (Page, Option<String>, Option<String>);

#[derive(Default)]
pub struct Filter {
    /// Keyed by the filter's own value, `""` for All. In memory only, or the
    /// first step after a launch would open a transcript nobody asked for.
    picks: HashMap<String, Option<Pick>>,
    /// Moves with every change of filter or space.
    moves: u64,
    /// A run of steps in progress, and where the reader was when it began.
    run: Option<Spot>,
    /// The menus whose dots show for a moment, after a step made without the
    /// pointer, by the flash each is on.
    flash: HashMap<&'static str, u64>,
    flashes: u64,
    pub swipe: Swipe,
    /// The chords' hint is up, under a filter with no menu to say them in.
    tip: bool,
}

fn spot(app: &App) -> Spot {
    (app.nav.page, app.nav.session.clone(), app.nav.new_bot.clone())
}

fn current_pick(app: &App) -> Option<Pick> {
    let Some(id) = app.nav.session.as_deref() else {
        return app.nav.new_bot.clone().map(Pick::Bot);
    };
    let session = app.store.session(id);
    let bot = session.filter(|s| !s.archived).and_then(|s| app.store.bot_at(&s.cwd));
    Some(match bot {
        Some(bot) => Pick::Bot(bot.id.clone()),
        None => Pick::Session(id.into()),
    })
}

fn flash(app: &mut App, menu: &'static str) {
    let filter = app.part_mut::<Filter>();
    filter.flashes += 1;
    let turn = filter.flashes;
    filter.flash.insert(menu, turn);
    app.after(FLASH, move |app, _| {
        let filter = app.part_mut::<Filter>();
        if filter.flash.get(menu) == Some(&turn) {
            filter.flash.remove(menu);
        }
    });
}

fn store_filter(app: &mut App, scope: &Scope, next: Option<String>) {
    let entries = scope.entries();
    let was = scope.at(&entries);
    app.prefs.set(scope::FILTER, next);
    if Scope::of(app).at(&entries) != was {
        flash(app, PROJECTS);
    }
}

/// Moves the list's scope, and takes the selection and the new task's project
/// with it. The list moves at once; the session waits for the steps to stop,
/// since opening one a step is what lagged a quick run through the projects.
pub fn change(app: &mut App, next: Option<String>) {
    let scope = Scope::of(app);
    if next == scope.filter {
        return;
    }
    let (here, pick) = (spot(app), current_pick(app));
    let filter = app.part_mut::<Filter>();
    // Mid-run the selection still belongs to the filter the run left. One made
    // since the last step ends the run, so it is kept.
    if filter.run.as_ref() != Some(&here) {
        filter.picks.insert(scope.filter.clone().unwrap_or_default(), pick);
    }
    filter.run = Some(here);
    filter.moves += 1;
    let turn = filter.moves;
    store_filter(app, &scope, next.clone());
    watch::follow(app);
    if let Some(path) = &next {
        let up = |server: &str| !app.store.offline.contains_key(server);
        if let Some(path) = scope.last_used(path, up) {
            select_project(app, path);
        }
    }
    app.after(SETTLE, move |app, tx| land(app, turn, tx));
}

/// The run stopped: opens what was last open under the filter it stopped on.
fn land(app: &mut App, turn: u64, tx: &mut Tx) {
    let here = spot(app);
    let filter = app.part_mut::<Filter>();
    if filter.moves != turn {
        return;
    }
    if filter.run.take() != Some(here) {
        return;
    }
    let scope = Scope::of(app);
    let key = scope.filter.clone().unwrap_or_default();
    let pick = app.part::<Filter>().and_then(|f| f.picks.get(&key).cloned().flatten());
    let settled = app.nav.settled;
    let action = match pick {
        // The settled list has no bots, and opening one would leave it.
        Some(Pick::Bot(id)) if !settled && app.store.bots.iter().any(|b| b.id == id) => Action::OpenBot(id),
        Some(Pick::Session(id)) if listed(app, &scope, &id) => Action::Open(id),
        _ => Action::Go(Page::NewTask),
    };
    app.act(action, tx);
}

/// Whether the list on screen still holds `id` under the filter in force: it
/// can have been settled, deleted or moved out of the space since.
fn listed(app: &App, scope: &Scope, id: &str) -> bool {
    let store = &app.store;
    let item = match app.nav.settled {
        true => store.settled.iter().flatten().find(|i| i.session_id == id),
        false => store.sessions.iter().find(|i| i.session_id == id),
    };
    let its = |path: &str| scope.filter.as_deref().is_none_or(|f| scope.same_project(path, f));
    item.is_some_and(|i| its(&i.project_path) || bots::in_tree(store, id))
}

/// Where the next new task goes, which the server remembers.
fn select_project(app: &mut App, path: String) {
    app.chats(|store| store.select_project(Some(&path)));
}

/// One place along the filter, wrapping: the chords, a tap and a swipe alike.
pub fn step(app: &mut App, delta: isize, tx: &mut Tx) {
    let scope = Scope::of(app);
    let entries = scope.entries();
    if entries.len() > 1 {
        app.act(Action::Tick, tx);
    }
    let at = scope.at(&entries) as isize + delta;
    change(
        app,
        entries[at.rem_euclid(entries.len() as isize) as usize].path.clone(),
    );
}

/// Moves the whole window to another space, and back to all its projects. The
/// one already up still goes back to them.
pub fn change_space(app: &mut App, next: Option<String>, tx: &mut Tx) {
    let scope = Scope::of(app);
    let moved = next != scope.space;
    leave(app, &scope, current_pick(app));
    scope::store_space(app, next.as_deref());
    store_filter(app, &scope, None);
    watch::follow(app);
    if moved {
        flash(app, SPACES);
    }
    // The composer's pick is `new-task`'s to move.
    keep_in_space(app, tx);
}

/// Records what the filter being left had open, and ends any run through them.
fn leave(app: &mut App, scope: &Scope, pick: Option<Pick>) {
    let filter = app.part_mut::<Filter>();
    filter.picks.insert(scope.filter.clone().unwrap_or_default(), pick);
    filter.moves += 1;
    filter.run = None;
}

/// `Action::Follow`: a task in `path` is about to show, so the filter goes to
/// its project, or to All where the project has no entry.
pub fn follow(app: &mut App, path: &str) {
    let scope = Scope::of(app);
    let Some(filter) = &scope.filter else { return };
    // Outside the space, `keep_in_space` puts the task away instead. No project
    // is in every one.
    if scope.same_project(path, filter) || !(scope::is_projectless(path) || scope.in_space(path)) {
        return;
    }
    leave(app, &scope, current_pick(app));
    let next = scope.holds(path).then(|| path.to_string());
    store_filter(app, &scope, next.clone());
    watch::follow(app);
    if let Some(path) = next {
        select_project(app, path);
    }
}

/// A session that settled is not reopened by going back to a filter.
pub fn forget(app: &mut App, session: &str) {
    for pick in app.part_mut::<Filter>().picks.values_mut() {
        if matches!(pick, Some(Pick::Session(id)) if id == session) {
            *pick = None;
        }
    }
}

/// Whether `session` may stay on screen: one known to be filed in another
/// space, or in none, may not. A bot's chat and its tasks go by the bot, and one
/// nobody can place is left alone.
pub fn may_show(app: &App, session: &str) -> bool {
    let scope = Scope::of(app);
    let path = app.store.session(session).map(|s| s.project_path.as_str());
    let by_project = || path.is_none_or(|p| scope.in_space(p));
    scope.by_bot(session).unwrap_or_else(by_project)
}

/// Whether bot `id` may be opened. One nobody lists is left alone.
pub fn may_show_bot(app: &App, id: &str) -> bool {
    let bot = app.store.bots.iter().find(|b| b.id == id);
    bot.is_none_or(|b| app.shows_bot(b))
}

/// Puts away a session, or a bot with no chat yet, that falls outside the space.
pub fn keep_in_space(app: &mut App, tx: &mut Tx) {
    // Half renamed, a space holds none of what has moved already.
    if app.store.retagging {
        return;
    }
    let gone = match app.nav.page {
        Page::Task => app.nav.session.as_deref().is_some_and(|id| !may_show(app, id)),
        Page::NewTask => app.nav.new_bot.as_deref().is_some_and(|id| !may_show_bot(app, id)),
        _ => false,
    };
    if gone {
        app.act(Action::Go(Page::NewTask), tx);
    }
}

/// The filter is on screen. With no project in the space it has nothing to
/// narrow, unless something it controls is still in force.
pub fn shown(app: &App, scope: &Scope) -> bool {
    scope.first().is_some() || scope.filter.is_some() || app.nav.settled || state(app).drafts_shown
}

fn flashing(app: &App, menu: &str) -> bool {
    app.part::<Filter>().is_some_and(|f| f.flash.contains_key(menu))
}

/// Shows an element while its band is hovered, or for a moment after a step.
pub fn reveal(e: El, showing: bool) -> El {
    e.group_opacity(if showing { 1.0 } else { 0.0 }, 1.0)
        .group_motion(REVEAL, REVEAL)
}

/// Enter and Space on a band that is no button: they step, or open the menu.
pub fn band_keys(band: El, menu: Option<(&'static str, &'static str, Side)>, step: fn(&mut App, &mut Tx)) -> El {
    band.on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
        let press = key.key == Key::Enter || matches!(&key.key, Key::Text(t) if t == " ");
        match menu {
            // The space switchers answer a press themselves, so only Down opens theirs.
            Some((id, trigger, side)) if key.key == Key::Down || (press && id == PROJECTS) => {
                hover::open_by_key(app, id, hover::at(trigger, side), tx)
            }
            _ if press => step(app, tx),
            _ => return false,
        }
        true
    })
}

/// The caps for both filter chords, their arrows in one cap where they share
/// modifiers, as `formatChords` folds them.
fn chords(app: &App) -> Vec<String> {
    let (mut prev, next) = (keycaps(app, Shortcut::FilterPrev), keycaps(app, Shortcut::FilterNext));
    match (prev.last().cloned(), next.last()) {
        (Some(a), Some(b)) if prev[..prev.len() - 1] == next[..next.len() - 1] => {
            prev.pop();
            prev.push(format!("{a}\u{2009}{b}"));
        }
        (Some(_), Some(_)) => {
            prev.push("/".into());
            prev.extend(next);
        }
        _ => prev.extend(next),
    }
    prev
}

fn caps(app: &App) -> Option<El> {
    let look = app.look();
    let caps = chords(app);
    (!caps.is_empty()).then(|| {
        row().gap(4.0).children(caps.iter().map(|cap| match cap.as_str() {
            "/" => text("/").font(type_::XS).color(look.c.muted_foreground),
            cap => kbd(look, cap),
        }))
    })
}

fn tap(app: &mut App, tx: &mut Tx) {
    app.part_mut::<Filter>().tip = false;
    hover::clicked(app, PROJECTS);
    // A press is always heard, even with nowhere to step.
    if Scope::of(app).first().is_none() {
        app.act(Action::Tick, tx);
    }
    step(app, 1, tx);
}

/// The full sidebar's filter: the project's name over its dots. The band is the
/// control, not the label: aiming at 20 characters is what read as the tap
/// working only sometimes.
pub fn band(app: &App, scope: &Scope) -> El {
    let look = app.look();
    let c = &look.c;
    let entries = scope.entries();
    let at = scope.at(&entries);
    let menu = entries.len() > PROJECT_MENU_FROM;
    let name = text(entries[at].name.clone())
        .font(type_::UI)
        .color(c.muted_foreground)
        .group_color(c.foreground)
        .group_motion(TRANSITION, TRANSITION)
        .truncate()
        .max_w(160.0);
    let showing = flashing(app, PROJECTS);
    // Hugs its own contents, so the dots sit under the label, not the band.
    let face = col()
        .max_w_full()
        .items_center()
        .gap(4.0)
        .child(name)
        .child(dots::track(look, entries.len(), at, |e| reveal(e, showing)));
    let mut band = col()
        .key(BAND)
        .role("button")
        .label(entries[at].name.clone())
        .hover_group_pointer()
        .grow(1.0)
        .min_w(0.0)
        .items_start()
        .py(4.0)
        .pl(4.0)
        .cursor(rune::Cursor::Pointer)
        .no_focus_ring()
        .child(face)
        .on_press(tap);
    band = band_keys(band, menu.then_some((PROJECTS, BAND, Side::Bottom)), tap);
    if menu {
        return band.on_hover_change(|app: &mut App, on: bool, _: &mut Tx| {
            hover::over_trigger(app, PROJECTS, hover::at(BAND, Side::Bottom), on)
        });
    }
    if entries.len() < 2 {
        return band;
    }
    band.hover_delays(TIP, Duration::ZERO)
        .on_hover_change(|app: &mut App, on: bool, _: &mut Tx| app.part_mut::<Filter>().tip = on)
        .on_focus_change(|app: &mut App, on: bool, tx: &mut Tx| {
            app.part_mut::<Filter>().tip = on && tx.focus_visible();
        })
}

/// The filter's own tooltip. Rune's says its words before its keys, and says
/// nothing where there are no words, as off a Mac.
fn tip(app: &App) {
    let up = app.part::<Filter>().is_some_and(|f| f.tip);
    let caps = caps(app);
    // One more project may have made it a menu, with the pointer still there.
    let entries = Scope::of(app).entries().len();
    let up = up && (2..=PROJECT_MENU_FROM).contains(&entries);
    if !up || app.rail() || (caps.is_none() && !HAS_SWIPE) {
        return;
    }
    let look = app.look();
    let ink = look.var("--popover-foreground");
    let words = HAS_SWIPE.then(|| text("or swipe anywhere on the sidebar").font(type_::XS).color(ink));
    let chip = row()
        .key("filter/tip")
        .role("tooltip")
        .inert()
        .items_center()
        .gap(6.0)
        .px(6.0)
        .py(6.0)
        .radius(radius::MD)
        .border(1.0, look.c.border)
        .border_layout()
        .children(caps)
        .children(words);
    let chip = shadows(popover_surface(look, chip), SHADOW_XS)
        .anchored_fit(BAND, Side::Bottom, Align::Start, 6.0)
        .anchored_margin(0.0);
    app.float(|layer| layer.push(chip));
}

/// A filter's pick on the rail, where its name has no room: the first letter
/// or digit knocked out of a filled square.
fn initial(app: &App, name: &str) -> El {
    let c = &app.look().c;
    let letter = name.chars().find(|ch| ch.is_alphanumeric());
    let letter = letter.map_or("?".to_string(), |ch| ch.to_uppercase().collect());
    let font = TextStyle {
        size: 10.0,
        line_height: 10.0,
        ..type_::semibold(type_::TINY)
    };
    row()
        .size(16.0, 16.0)
        .center()
        .radius(4.0)
        .fill(c.muted_foreground)
        .group_fill(c.foreground)
        .group_motion(TRANSITION, TRANSITION)
        .child(text(letter).font(font).color(c.background))
}

/// The rail's form of either switcher: a glyph over its dots, the name beside
/// it. `name` is `None` for All, which draws `all`.
struct RailBand<'a> {
    key: &'static str,
    menu: Option<&'static str>,
    flashing: bool,
    label: String,
    kind: &'static str,
    name: Option<&'a str>,
    all: &'static rune::Icon,
    count: usize,
    at: usize,
}

impl RailBand<'_> {
    fn draw(self, app: &App, tap: fn(&mut App, &mut Tx)) -> El {
        let look = app.look();
        let glyph = match self.name {
            Some(name) => initial(app, name),
            None => icon(self.all, 16.0)
                .color(look.c.muted_foreground)
                .group_color(look.c.foreground)
                .group_motion(TRANSITION, TRANSITION),
        };
        let flashing = self.flashing;
        let key = self.key;
        let mut band = col()
            .key(key)
            .role("button")
            .label(format!("{}: {}", self.kind, self.label))
            .hover_group_pointer()
            .items_center()
            .gap(4.0)
            .pt(8.0)
            .pb(4.0)
            .radius(radius::MD)
            .cursor(rune::Cursor::Pointer)
            .hover_fill(fade(look.sidebar_selected(), 0.5))
            .hover_motion(TRANSITION, TRANSITION)
            .child(glyph)
            .child(dots::track(look, self.count, self.at, |e| reveal(e, flashing)))
            .on_press(tap);
        band = band_keys(band, self.menu.map(|id| (id, key, Side::Right)), tap);
        // Shut while the menu is open, which lists the same where the tip would sit.
        if self.menu.is_none_or(|id| app.menu(id).is_none()) {
            band = band.help(self.label).help_side(Side::Right);
        }
        if let Some(id) = self.menu {
            band = band.on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| {
                hover::over_trigger(app, id, hover::at(key, Side::Right), on)
            });
        }
        crate::pressable(app, band)
    }
}

pub fn rail_band(app: &App, scope: &Scope) -> El {
    let entries = scope.entries();
    let at = scope.at(&entries);
    let entry = &entries[at];
    let band = RailBand {
        key: BAND,
        menu: (entries.len() > PROJECT_MENU_FROM).then_some(PROJECTS),
        flashing: flashing(app, PROJECTS),
        label: entry.name.clone(),
        kind: "Project",
        name: entry.path.as_ref().map(|_| entry.name.as_str()),
        all: &hero::FOLDER,
        count: entries.len(),
        at,
    };
    band.draw(app, tap).w_full()
}

/// The rail's space switcher, at its foot.
pub fn rail_spaces(app: &App, scope: &Scope) -> Option<El> {
    if scope.spaces.is_empty() {
        return None;
    }
    let band = RailBand {
        key: SPACE_BAND,
        menu: crate::spaces::has_menu(scope).then_some(SPACES),
        flashing: flashing(app, SPACES),
        label: crate::spaces::name(scope).into(),
        kind: "Space",
        name: scope.space.as_deref(),
        all: &hero::SQUARE3_STACK3_D,
        count: scope.spaces.len() + 1,
        at: crate::spaces::at(scope),
    };
    Some(band.draw(app, crate::spaces::tap).w(40.0))
}

/// The open filter or space menu.
pub fn float(app: &App) {
    tip(app);
    let Some(open) = &app.menu else { return };
    let (id, entries, align) = match open.id.as_str() {
        PROJECTS => {
            let mut rows = project_rows(app);
            rows.extend([Entry::Separator, Entry::El(hint(app))]);
            (PROJECTS, rows, Align::Start)
        }
        SPACES => {
            let align = if app.rail() { Align::End } else { Align::Start };
            (SPACES, crate::spaces::rows(app), align)
        }
        _ => return,
    };
    // As wide as what it hangs off, and never under 208.
    let band = match app.sidebar_width() {
        Some(width) if id == PROJECTS && !app.rail() => width - 12.0 - 8.0 - crate::list::TOOLS,
        _ => 0.0,
    };
    let menu = Menu::new(id, open.at.clone(), entries)
        .width(band.max(208.0))
        .align(align)
        .ui_text()
        .rested(hover::rested(app, id))
        .on_hover(move |app: &mut App, on, _| hover::over_menu(app, id, on));
    app.float(|layer| menu.build(app.look(), layer, move |app: &mut App, _| hover::shut(app, id)));
}

fn project_rows(app: &App) -> Vec<Entry<App>> {
    let scope = Scope::of(app);
    let entries = scope.entries();
    // The stored value itself, so a project that has gone ticks nothing.
    let stored = scope.filter.clone();
    let row = |e: scope::Entry| {
        let on = e.path == stored;
        let to = e.path.clone();
        let item = Item::new(e.name).checked(on).truncate();
        let item = item.on_select(move |app: &mut App, _| change(app, to.clone()));
        // Two projects can share a folder name.
        match e.path {
            Some(path) => item.title(path).into(),
            None => item.into(),
        }
    };
    entries.into_iter().map(row).collect()
}

/// The tooltip's hint, moved into the menu, which opens where the tooltip would.
fn hint(app: &App) -> El {
    let look = app.look();
    let caps = caps(app);
    let swipe = HAS_SWIPE.then(|| {
        text("or swipe the sidebar")
            .font(type_::XS)
            .color(look.c.muted_foreground)
    });
    col()
        .items_start()
        .gap(4.0)
        .px(8.0)
        .py(4.0)
        .children(caps)
        .children(swipe)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ui_base::store::Read;
    use ui_base::{Part, Place, fixture, json};

    const DRAY: &str = fixture::DRAY;
    const SITE: &str = fixture::SITE;

    /// Two projects, a bot, and a session in each project.
    pub fn app() -> App {
        let mut app = App::with_parts(&[&crate::Sidebar]);
        fixture::world(&mut app);
        app.answers(&[
            ("set_last_selected_project", json!(null)),
            ("list_projects", projects(None)),
            ("list_bots", json!([])),
            ("bot_previews", json!({})),
            ("mark_session_read", json!(null)),
        ]);
        app
    }

    fn projects(space: Option<&str>) -> ui_base::Value {
        json!([
            { "path": DRAY, "name": "dray", "space": space, "lastSelected": "" },
            { "path": SITE, "name": "site", "space": null, "lastSelected": "" },
        ])
    }

    /// Lets the steps settle, as the timer does in the app.
    fn settle(app: &mut App) {
        let turn = app.part_mut::<Filter>().moves;
        land(app, turn, &mut Tx::default());
    }

    fn at(app: &App) -> Spot {
        spot(app)
    }

    fn task(id: &str) -> Spot {
        (Page::Task, Some(id.into()), None)
    }

    fn drawn(app: &App) -> Vec<String> {
        let runs = crate::runs::runs(app);
        let rows = runs.iter().flat_map(|r| r.rows());
        rows.map(|r| r.item.session_id.clone()).collect()
    }

    #[test]
    fn a_space_with_no_project_draws_no_filter() {
        let mut app = app();
        assert!(shown(&app, &Scope::of(&app)));
        app.prefs.set("ade.spaces", vec!["Empty".to_string()]);
        app.prefs.set("ade.space", "Empty");
        assert!(!shown(&app, &Scope::of(&app)));
        app.nav.settled = true;
        assert!(shown(&app, &Scope::of(&app)), "its toggle is the way back");
        app.nav.settled = false;
        app.part_mut::<crate::State>().drafts_shown = true;
        assert!(shown(&app, &Scope::of(&app)), "and so is the drafts' own");
    }

    #[test]
    fn a_filter_comes_back_to_what_was_open_in_it() {
        let mut app = app();
        app.open("idle");
        change(&mut app, Some(SITE.into()));
        assert_eq!(drawn(&app), ["site"]);
        assert_eq!(at(&app), task("idle"), "the session waits for the steps to stop");
        settle(&mut app);
        assert_eq!(app.nav.page, Page::NewTask, "nothing was ever open there");
        app.open("site");
        change(&mut app, None);
        settle(&mut app);
        assert_eq!(at(&app), task("idle"));
        change(&mut app, Some(SITE.into()));
        settle(&mut app);
        assert_eq!(at(&app), task("site"));
    }

    #[test]
    fn the_next_new_task_goes_where_the_filter_is() {
        let mut app = app();
        change(&mut app, Some(SITE.into()));
        assert_eq!(app.store.project.as_deref(), Some(SITE));
        change(&mut app, None);
        assert_eq!(app.store.project.as_deref(), Some(SITE), "All names no project");
    }

    #[test]
    fn leaving_a_space_shows_every_project() {
        let mut app = app();
        app.prefs.set("ade.space", "Work");
        app.prefs.set(scope::FILTER, DRAY);
        app.act(ui_base::Action::LeaveSpace, &mut Tx::default());
        let scope = Scope::of(&app);
        assert_eq!((scope.space, scope.filter), (None, None));
    }

    #[test]
    fn a_run_of_steps_records_only_the_filter_it_left() {
        let mut app = app();
        app.open("idle");
        let mut tx = Tx::default();
        step(&mut app, 1, &mut tx);
        step(&mut app, 1, &mut tx);
        assert_eq!(app.prefs.str(scope::FILTER), Some(SITE));
        step(&mut app, 1, &mut tx);
        assert_eq!(app.prefs.str(scope::FILTER), None, "it wraps to All");
        settle(&mut app);
        assert_eq!(at(&app), task("idle"));
        assert!(!app.part_mut::<Filter>().picks.contains_key(DRAY));
    }

    #[test]
    fn a_move_since_the_last_step_ends_the_run() {
        let mut app = app();
        app.open("idle");
        change(&mut app, Some(SITE.into()));
        app.open("site");
        settle(&mut app);
        assert_eq!(at(&app), task("site"), "the reader went somewhere themselves");
    }

    #[test]
    fn a_settled_or_missing_session_is_not_reopened() {
        let mut app = app();
        app.open("site");
        change(&mut app, Some(DRAY.into()));
        settle(&mut app);
        forget(&mut app, "site");
        change(&mut app, None);
        settle(&mut app);
        assert_eq!(app.nav.page, Page::NewTask);
    }

    #[test]
    fn a_bot_is_remembered_under_any_filter() {
        let mut app = app();
        app.open("bot-chat");
        change(&mut app, Some(SITE.into()));
        settle(&mut app);
        change(&mut app, None);
        settle(&mut app);
        assert_eq!(at(&app), task("bot-chat"));
    }

    #[test]
    fn a_task_in_another_project_takes_the_filter_with_it() {
        let mut app = app();
        follow(&mut app, SITE);
        assert_eq!(app.prefs.str(scope::FILTER), None, "All shows it already");
        app.prefs.set(scope::FILTER, DRAY);
        follow(&mut app, SITE);
        assert_eq!(app.prefs.str(scope::FILTER), Some(SITE));
        follow(&mut app, "/somewhere/detached");
        assert_eq!(app.prefs.str(scope::FILTER), None);
    }

    #[test]
    fn a_space_puts_away_what_is_filed_elsewhere() {
        let mut app = app();
        app.store.land_projects(projects(Some("Work")));
        app.answers(&[
            ("set_last_selected_project", json!(null)),
            ("list_projects", projects(Some("Work"))),
            ("bot_previews", json!({})),
        ]);
        let mut tx = Tx::default();
        app.prefs.set(scope::FILTER, SITE);
        app.open("site");
        change_space(&mut app, Some("Work".into()), &mut tx);
        assert_eq!(app.nav.page, Page::NewTask);
        assert_eq!(app.prefs.str(scope::FILTER), None);
        assert!(!drawn(&app).contains(&"site".to_string()));
        app.act(Action::Open("site".into()), &mut tx);
        assert_eq!(app.nav.page, Page::NewTask, "opened from a notice, say");
        app.act(Action::Open("bot-chat".into()), &mut tx);
        assert_eq!(app.nav.page, Page::NewTask, "its bot is in no space");
        app.act(Action::Open("nobody-knows".into()), &mut tx);
        assert_eq!(at(&app), task("nobody-knows"), "left alone where it cannot be placed");
        crate::spaces::tap(&mut app, &mut tx);
        assert!(Scope::of(&app).space.is_none(), "a click wraps to All");
    }

    /// Files the one bot, whose chat is `bot-chat`, and gives it `site`.
    fn file_bot<'a>(app: &mut App, space: impl Into<Option<&'a str>>) {
        let space: Option<&str> = space.into();
        let path = app.store.bots[0].path.clone();
        app.store.land_bots(json!([
            { "id": "b", "name": "B", "path": path, "created": "2026-01-01T00:00:00Z", "space": space, "takesSpace": true },
        ]));
        let site = app.store.sessions.iter_mut().find(|i| i.session_id == "site").unwrap();
        site.parent_session_id = Some("bot-chat".into());
    }

    #[test]
    fn a_filed_bot_and_its_tasks_show_in_its_space_alone() {
        let mut app = app();
        app.store.land_projects(projects(Some("Work")));
        file_bot(&mut app, "Home");
        app.prefs.set("ade.spaces", json!(["Work", "Home"]));
        app.open("bot-chat");
        let mut tx = Tx::default();
        change_space(&mut app, Some("Work".into()), &mut tx);
        assert_eq!(at(&app), (Page::NewTask, None, None));
        app.act(Action::Open("bot-chat".into()), &mut tx);
        app.act(Action::OpenBot("b".into()), &mut tx);
        assert_eq!(at(&app), (Page::NewTask, None, None));
        assert!(app.bots_here().is_empty());
        assert!(!may_show(&app, "site") && may_show(&app, "idle"));

        change_space(&mut app, Some("Home".into()), &mut tx);
        assert_eq!(app.bots_here().len(), 1);
        assert!(
            may_show(&app, "site"),
            "its project is in no space, its bot in this one"
        );
        app.act(Action::Open("site".into()), &mut tx);
        assert_eq!(at(&app), task("site"));
        change_space(&mut app, None, &mut tx);
        assert_eq!(at(&app), task("site"));

        // In no space it is under All alone, a task in a project of this one too.
        file_bot(&mut app, None);
        assert!(may_show(&app, "site") && app.bots_here().len() == 1);
        app.store
            .land_projects(json!([{ "path": SITE, "name": "site", "space": "Home", "lastSelected": "" }]));
        change_space(&mut app, Some("Home".into()), &mut tx);
        assert_eq!(at(&app), (Page::NewTask, None, None));
        assert!(!may_show(&app, "site") && app.bots_here().is_empty());
        assert!(!drawn(&app).contains(&"site".to_string()));
    }

    #[test]
    fn a_rename_half_done_puts_nothing_away() {
        let mut app = app();
        file_bot(&mut app, "Home");
        app.prefs.set("ade.spaces", json!(["Home"]));
        app.prefs.set("ade.space", "Home");
        app.open("bot-chat");
        app.store.retagging = true;
        file_bot(&mut app, "House");
        crate::Sidebar.landed(&Read::Bots, &mut app, &mut Tx::default());
        assert_eq!(at(&app), task("bot-chat"));
        app.store.retagging = false;
        crate::Sidebar.landed(&Read::Bots, &mut app, &mut Tx::default());
        assert_eq!(at(&app), (Page::NewTask, None, None));
    }

    #[test]
    fn a_project_filed_elsewhere_takes_its_open_task_with_it() {
        let mut app = app();
        app.store.land_projects(projects(Some("Work")));
        app.prefs.set("ade.space", "Work");
        app.open("idle");
        crate::Sidebar.landed(&Read::Projects, &mut app, &mut Tx::default());
        assert_eq!(at(&app), task("idle"));
        app.prefs.set("ade.spaces", vec!["Work".to_string()]);
        app.store.land_projects(projects(Some("Home")));
        crate::Sidebar.landed(&Read::Projects, &mut app, &mut Tx::default());
        assert_eq!(app.nav.page, Page::NewTask);
    }

    #[test]
    fn a_page_over_a_new_task_remembers_no_task() {
        let mut app = app();
        let mut tx = Tx::default();
        app.open("idle");
        app.act(Action::Go(Page::NewTask), &mut tx);
        app.act(Action::Go(Page::Issues), &mut tx);
        assert_eq!(current_pick(&app), None);
    }

    #[test]
    fn a_bot_with_no_chat_is_what_a_filter_remembers() {
        let mut app = app();
        let mut tx = Tx::default();
        app.store.land_bots(json!([
            { "id": "new", "name": "New", "path": "/bots/new", "created": "2026-01-01T00:00:00Z" },
        ]));
        app.open("idle");
        app.nav.settled = true;
        app.act(Action::OpenBot("new".into()), &mut tx);
        assert_eq!(at(&app), (Page::NewTask, None, Some("new".into())));
        assert!(!app.nav.settled, "the settled list has no bots' chats");
        app.act(Action::Go(Page::Issues), &mut tx);
        assert_eq!(
            current_pick(&app),
            Some(Pick::Bot("new".into())),
            "Issues only covers it"
        );
        app.act(Action::Go(Page::NewTask), &mut tx);
        assert_eq!(current_pick(&app), None);
    }

    #[test]
    fn a_task_with_no_project_shows_from_under_a_filter_and_a_space() {
        let mut app = app();
        app.store.land_projects(projects(Some("Work")));
        app.prefs.set("ade.space", "Work");
        app.prefs.set(scope::FILTER, DRAY);
        follow(&mut app, SITE);
        assert_eq!(
            app.prefs.str(scope::FILTER),
            Some(DRAY),
            "filed elsewhere, so it is put away"
        );
        follow(&mut app, "/:no-project");
        assert_eq!(app.prefs.str(scope::FILTER), None);
    }

    #[test]
    fn the_space_already_up_goes_back_to_all_its_projects() {
        let mut app = app();
        app.store.land_projects(projects(Some("Work")));
        app.prefs.set("ade.space", "Work");
        app.prefs.set(scope::FILTER, DRAY);
        change_space(&mut app, Some("Work".into()), &mut Tx::default());
        assert_eq!(app.prefs.str(scope::FILTER), None);
        assert!(!flashing(&app, SPACES), "the space did not move");
    }

    #[test]
    fn the_switcher_is_drawn_once_a_space_exists() {
        let mut app = app();
        assert!(app.draw(Place::SpaceSwitcher).is_none());
        app.store.land_projects(projects(Some("Work")));
        assert!(app.draw(Place::SpaceSwitcher).is_some());
        app.prefs.set("ade.sidebarWidth", 56.0);
        assert!(app.draw(Place::SpaceSwitcher).is_none(), "the rail has its own");
    }

    #[test]
    fn both_chords_share_a_cap() {
        let app = App::bare();
        let caps = chords(&app);
        assert_eq!(caps.len(), 3);
        assert_eq!(caps[2], "←\u{2009}→");
    }
}
