//! The row itself: where it starts, its tabs, + and its menu, and the far end
//! (`ViewTabs`).

use rune::{Anim, El, Side, Spring, SpringPair, Transition, Tx, el, icon, row, text};
use ui_base::cloud::LOCAL;
use ui_base::icons::lucide;
use ui_base::kit::{At, Entry, Menu, grow, menu_trigger};
use ui_base::store::one_line;
use ui_base::{App, Engine, Page, Place, Shortcut, TerminalPlace, View, fade, radius, type_};

use crate::acts;
use crate::drag::{LIST, drags};
use crate::marks::{Mark, shortcut_keys};
use crate::row::{
    Item, Row, elsewhere, hidden_parent, item_of, items, machine_name, row as shown_row, rows, terminal_places,
};
use crate::tab::{Pose, Wiring, reached, tab};
use crate::tasks::PickKind;

type MenuItem = ui_base::kit::Item<App>;

/// +'s menu, wherever the row is.
pub const PLUS: &str = "tabs/plus";
/// How far the first tab travels from the sheet's edge before its left foot is
/// whole: the sheet's 8px corner and a 10px flare, side by side.
const FIRST_CURVE: f32 = 18.0;

/// Where the row starts.
#[derive(Clone, Copy, PartialEq)]
pub enum Start {
    /// On the sheet's left edge, which runs straight up into the first tab while it is lit.
    Sheet,
    /// Right after the sidebar toggle, with room for the first tab's left foot.
    Toggle,
    /// After a breadcrumb.
    Crumb,
}

/// What sits left of the row where the sidebar does not reach that far.
fn lead(app: &App) -> f32 {
    let lights = cfg!(target_os = "macos") && !app.window.get().full_screen;
    if lights { 114.0 } else { 48.0 }
}

pub fn start(app: &App) -> Start {
    if shown_row(app).is_some_and(|r| crumb(app, &r).is_some()) {
        Start::Crumb
    } else if app.sidebar_width().is_some_and(|w| w >= lead(app)) {
        Start::Sheet
    } else {
        Start::Toggle
    }
}

/// How much of the first tab's left foot shows, `0.0` to `1.0`. Flush with the
/// sheet it has none, until a drag moves it off the edge.
fn first_foot(app: &App) -> f32 {
    if start(app) != Start::Sheet {
        return 1.0;
    }
    rows(app).drag.first_out().min(FIRST_CURVE) / FIRST_CURVE
}

/// The main sheet's top-left corner, which shares the first tab's travel 8:10
/// with its foot, so the two curves always meet at the floor.
pub fn sheet_corner(app: &App) -> Option<f32> {
    let first_lit = match app.nav.page {
        Page::Task => shown_row(app).is_some_and(|r| items(app, &r).first().is_some_and(|i| i.active)),
        Page::NewTask if crate::new_task::up(app) => crate::new_task::items(app).first().is_some_and(|i| i.active),
        _ => false,
    };
    (first_lit && start(app) == Start::Sheet).then(|| radius::SHEET * first_foot(app))
}

/// The titlebar's row, on the pages that have one.
pub fn titlebar(app: &App) -> Option<El> {
    match app.nav.page {
        Page::NewTask if crate::new_task::up(app) => Some(crate::new_task::strip(app)),
        Page::Task => {
            let row = shown_row(app)?;
            Some(session_strip(app, &row))
        }
        _ => None,
    }
}

const WIRING: Wiring = Wiring {
    pick: acts::press,
    close: acts::close,
    arranged: true,
};

fn session_strip(app: &App, of: &Row) -> El {
    let items = items(app, of);
    let lone = items.len() == 1;
    let eases = rows(app).easing(&of.id);
    let shown = app.nav.session.as_deref().unwrap_or(&of.id);
    plus_menu(app, of);
    tab_menu(app);

    let mut far = Vec::new();
    // The lit task's, over a bot's row: it can run on another machine than the bot.
    if let Some(name) = elsewhere(app, shown).filter(|_| ui_splits::groups::active(app).is_none()) {
        far.push(row_machine(app, &name));
    }
    if let Some(branch) = app.draw(Place::Branch(shown)) {
        let far_end = appears(row()).key("tabs/branch").min_w(26.0).shrink_by(999.0);
        far.push(far_end.pl(8.0).child(branch));
    }
    let hint = (!lone).then(|| step_hint(app)).flatten();
    let strip = tabs(app, &of.id, items, WIRING, eases)
        .child(settled(plus(app), eases))
        .child(settled(hint.unwrap_or_else(|| grow().min_w(0.0)), eases))
        .children(far);
    let Some(crumb) = crumb(app, of) else { return strip };
    // From beside the toggle, over the sidebar: the header's own place for it.
    let back = lead(app) - app.sidebar_width().unwrap_or(0.0).max(lead(app));
    row()
        .h_full()
        // A set width would keep its end where the margin found it.
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(8.0)
        .ml(back)
        .child(crumb)
        .child(strip)
}

/// The row's box and its tabs. It clips rather than scrolls: past every tab's
/// icon floor there is nothing left to give.
pub fn tabs(app: &App, id: &str, items: Vec<Item>, wiring: Wiring, eases: bool) -> El {
    let (before, pad) = match start(app) {
        // The first tab's border sits in the column the sheet's ring takes.
        Start::Sheet => (-1.0, 0.0),
        Start::Toggle => (-17.0, 13.0),
        Start::Crumb => (-4.0, 3.0),
    };
    let foot = first_foot(app);
    let drag = &rows(app).drag.0;
    let held = drag.dragging();
    let drags = wiring
        .arranged
        .then(|| drags(items.iter().map(|i| i.key.clone()).collect()));
    let strip = row()
        // One row for every session, so its far end fades in on arrival alone.
        .key(LIST)
        .role("tablist")
        .h_full()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .items_center()
        .gap(2.0)
        .ml(before)
        .pl(pad)
        .clip_soft(0.0)
        .transition(Transition::none())
        .frame_motion(Anim::INSTANT);
    drag.list(strip)
        .children(items.into_iter().enumerate().map(|(i, item)| {
            let pose = Pose {
                held: held == Some(i),
                foot: if i == 0 { foot } else { 1.0 },
            };
            let key = item.key.clone();
            let e = tab(app, id, item, wiring, pose);
            let e = match &drags {
                Some(drags) => drag.item(i, &key, drags.grip(i, e)),
                None => e,
            };
            settled(e, eases || held.is_some())
        }))
}

/// Whole as it mounts, and moved at once unless the row is easing.
pub fn settled(e: El, eases: bool) -> El {
    let e = e.mount_whole();
    if eases { e } else { e.instant_changes() }
}

/// The way back from a hidden session to the one that started it.
fn crumb(app: &App, of: &Row) -> Option<El> {
    let parent = item_of(app, &hidden_parent(app, of)?)?;
    let c = &app.look().c;
    let id = parent.session_id.clone();
    let name = format!("{} /", one_line(&parent.title));
    let title = text(name.as_str())
        .font(type_::UI)
        .color(c.muted_foreground)
        .group_color(c.foreground)
        .truncate();
    let link = reached(app.look(), row())
        .key("tabs/crumb")
        .label(name)
        .max_w(160.0)
        .hover_group_pointer()
        .cursor(rune::Cursor::Pointer)
        .child(title)
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(ui_base::Action::Open(id.clone()), tx));
    Some(link)
}

/// + at the end of the row, where a browser keeps it.
pub fn plus(app: &App) -> El {
    let c = &app.look().c;
    let open = app.menu(PLUS).is_some();
    let over = fade(c.foreground, 0.05);
    let button = reached(app.look(), row())
        .key(PLUS)
        .role("button")
        .label("Add a tab")
        .expanded(open)
        .size(28.0, 28.0)
        .center()
        .radius(radius::MD)
        .hover_fill(over)
        .hover_group_pointer()
        .child(
            icon(&lucide::PLUS, 14.0)
                .color(c.muted_foreground)
                .group_color(c.foreground),
        );
    menu_trigger(button, |app: &mut App, _: &mut Tx| {
        app.open_menu(PLUS, At::Key(PLUS.into(), Side::Bottom));
    })
}

/// The chords that step the row, said beside it once there is a row to step.
/// It wraps rather than shrinks: a hint that does not fit whole drops to a
/// second line the fixed height clips, and no tab gives up width for it.
fn step_hint(app: &App) -> Option<El> {
    let caps = shortcut_keys(
        app,
        &[Shortcut::TabPrev, Shortcut::TabNext],
        app.look().c.muted_foreground,
    )?;
    let hint = row()
        .h(28.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .clip_soft(0.0)
        .child(el().size(0.0, 28.0))
        .child(row().pl(8.0).opacity(0.5).child(caps));
    Some(hint)
}

/// `animate-in fade-in duration-200`, and moved with the row at once.
fn appears(e: El) -> El {
    let fade = SpringPair::new(Spring::smooth(0.2, 0.0), Spring::NONE);
    e.transition(Transition::opacity().springs(fade))
        .enter_in_instant()
        .frame_motion(Anim::INSTANT)
}

/// The row's far end names a remote session's machine; this computer goes unnamed.
fn row_machine(app: &App, name: &str) -> El {
    let c = &app.look().c;
    appears(row())
        .key("tabs/machine")
        .min_w(26.0)
        .shrink_by(999.0)
        .pl(8.0)
        .gap(4.0)
        .items_center()
        .clip_soft(0.0)
        .child(icon(&lucide::SERVER, 14.0).color(c.muted_foreground))
        .child(text(name).font(type_::UI).color(c.muted_foreground).truncate())
}

/// Shared by both rows' + menus. The new-task page's gives no keys back to +.
pub fn float_plus(app: &App, entries: Vec<Entry<App>>, returns: bool) {
    let Some(open) = app.menu(PLUS) else { return };
    let menu = Menu::new(PLUS.to_string() + "/menu", open.at.clone(), entries)
        .auto_width()
        .min_width(160.0)
        .submenus(open.sub.clone(), |app: &mut App, sub| {
            if let Some(open) = &mut app.menu {
                open.sub = sub;
            }
        });
    let menu = if returns { menu } else { menu.no_focus_return() };
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

/// One line of a Terminal submenu.
pub fn terminal_entry(app: &App, place: &TerminalPlace, open: fn(&mut App, &TerminalPlace, &mut Tx)) -> Entry<App> {
    let look = app.look();
    let font = rune::TextStyle {
        size: 14.0,
        line_height: 20.0,
        ..type_::UI
    };
    // `ml-auto pl-4`: a name as long as the menu still stands clear of it.
    let quiet = |words: String| {
        let words = text(words).font(font).color(look.c.muted_foreground);
        let lit = look.var("--accent-foreground");
        row().pl(16.0).shrink_by(0.0).child(words.group_color(lit))
    };
    let item = match place {
        TerminalPlace::Own { server } => MenuItem::new(machine_name(app, server))
            .lead(Mark::Server.in_menu(app))
            .trail(quiet("Default".into())),
        TerminalPlace::Task {
            server, session, title, ..
        } => {
            let name = text(title.clone()).font(font).color(look.var("--popover-foreground"));
            // Drawn here for the title's own `max-w-32`.
            let drawn = row()
                .w_full()
                .px(6.0)
                .py(4.0)
                .gap(6.0)
                .items_center()
                .child(Mark::Face(session.clone()).in_menu(app))
                .child(name.truncate().max_w(128.0))
                .child(grow().min_w(0.0).ml(-6.0))
                .child(quiet(machine_name(app, server)));
            MenuItem::new(title.clone()).drawn(drawn)
        }
        TerminalPlace::Machine { server } => MenuItem::new(machine_name(app, server)).lead(Mark::Server.in_menu(app)),
    };
    let place = place.clone();
    item.on_select(move |app: &mut App, tx: &mut Tx| open(app, &place, tx))
        .into()
}

fn open_terminal(app: &mut App, place: &TerminalPlace, tx: &mut Tx) {
    acts::new_terminal(app, place, tx);
}

fn plus_menu(app: &App, row: &Row) {
    if app.menu(PLUS).is_none() {
        return;
    }
    let (changes, files) = rows(app).remember(&row.id, |m| (m.changes, m.files));
    let bot = row.bot();
    let no_file = || app.tabs(View::Files, &row.id).is_none_or(|t| t.is_empty());
    let view = |mark: Mark, label: &str, kind: PickKind| {
        MenuItem::new(label)
            .lead(mark.in_menu(app))
            .on_select(move |app: &mut App, tx: &mut Tx| drop(acts::add_view(app, kind, tx)))
    };
    let mut entries: Vec<Entry<App>> = Vec::new();
    // A bot's row offers both every time, each a new pick; its own folder is no
    // repository, so with no task there is no Diff to offer.
    if bot.is_some() || !changes {
        let none = bot.is_some_and(|b| crate::row::bot_tasks(app, b).is_empty());
        entries.push(view(Mark::Diff, "Diff", PickKind::Changes).disabled(none).into());
    }
    if bot.is_some() || (!files && no_file()) {
        entries.push(view(Mark::Folder, "Files", PickKind::Files).into());
    }
    let places = terminal_places(app, row);
    let own = places[0].clone();
    let name = match &own {
        TerminalPlace::Own { server } if server != LOCAL => format!("Terminal on {}", app.cloud.server_name(server)),
        _ => "Terminal".into(),
    };
    // A button as well as a submenu: a click or Enter opens the row's own
    // terminal, the pointer or → the others.
    let terminal = MenuItem::new(name)
        .lead(Mark::Terminal.in_menu(app))
        .on_select(move |app: &mut App, tx: &mut Tx| open_terminal(app, &own, tx));
    entries.push(match places.len() {
        1 => terminal.into(),
        _ => {
            let list = places.iter().map(|p| terminal_entry(app, p, open_terminal)).collect();
            terminal.submenu(list).submenu_min_width(160.0).into()
        }
    });
    if Engine::here(app) {
        let mut browser = MenuItem::new("Browser")
            .lead(Mark::Globe.in_menu(app))
            .on_select(|app: &mut App, tx: &mut Tx| acts::new_page(app, tx));
        if let Some(caps) = shortcut_keys(app, &[Shortcut::BrowserNewTab], app.look().var("--accent-foreground")) {
            browser = browser.trail(caps.pl(16.0));
        }
        entries.push(browser.into());
    }
    float_plus(app, entries, true);
}

/// A page's right-click menu.
fn tab_menu(app: &App) {
    let Some(open) = &app.menu else { return };
    let Some(key) = open.id.strip_prefix(acts::TAB_MENU) else {
        return;
    };
    let key = key.to_string();
    let copy = MenuItem::new("Duplicate tab")
        .icon(&lucide::COPY_PLUS)
        .on_select(move |app: &mut App, tx: &mut Tx| acts::duplicate(app, &key, tx));
    let menu = Menu::new(open.id.clone(), open.at.clone(), vec![copy.into()])
        .width(160.0)
        .ui_text();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}
