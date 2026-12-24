//! The Library section (`LibrarySection.tsx`).

use rune::{Cursor, El, Icon, PointerPress, Side, TextEdit, Tx, col, icon, row, text, text_input};
use ui_base::icons::{hero, lucide};
use ui_base::kit::{At, Button, Entry as Line, Item, Look, Menu, Size, Variant, focus_ring};
use ui_base::{Action, App, fade, radius, type_};

use crate::library::{Entry, Group, Kind, entries, groups_in, is_markdown, narrow};
use crate::state::{self, State, state};
use crate::{COUNT, error};

/// Past this many the section grows a search and a filter, and shows this many at a time.
const PAGE: usize = 10;
const QUERY: &str = "library/query";
const FILTER: &str = "library/filter";

/// Lucide's pin filled as well as stroked, as `fill-current` draws it.
static PINNED: Icon = Icon::svg(
    "lucide-pin-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"></path><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"></path></svg>"##,
);

/// `dray::GLOBE_FILLED` with its lines cut out of the shape: Rune draws no `<mask>`
/// in an icon, so the generated one comes out a plain disc.
static GLOBE: Icon = Icon::svg(
    "dray-globe-cut",
    r##"<svg viewBox="0 0 16 16" fill="currentColor"><path d="M1.675 5A7 7 0 0 1 6.408 1.183A3.6 7.6 0 0 0 4.692 5ZM5.88 5A2.4 6.4 0 0 1 10.12 5ZM14.325 5A7 7 0 0 0 9.592 1.183A3.6 7.6 0 0 1 11.308 5ZM1.235 6.2A7 7 0 0 0 1.235 9.8L4.502 9.8A3.6 7.6 0 0 1 4.502 6.2ZM5.697 6.2A2.4 6.4 0 0 0 5.697 9.8L10.303 9.8A2.4 6.4 0 0 0 10.303 6.2ZM14.765 6.2A7 7 0 0 1 14.765 9.8L11.498 9.8A3.6 7.6 0 0 0 11.498 6.2ZM1.675 11A7 7 0 0 0 6.408 14.817A3.6 7.6 0 0 1 4.692 11ZM5.88 11A2.4 6.4 0 0 0 10.12 11ZM14.325 11A7 7 0 0 1 9.592 14.817A3.6 7.6 0 0 0 11.308 11Z"></path></svg>"##,
);

/// What the section shows once filtered, searched and cut to a page.
struct Shown {
    count: usize,
    big: bool,
    groups: Vec<Group>,
    filter: Option<Group>,
    found: Vec<Entry>,
    page: usize,
}

fn shown(state: &State, session: &str) -> Shown {
    let all = entries(&state.library);
    let count = all.len();
    let big = count > PAGE;
    let groups = groups_in(&all);
    let filterable = big && groups.len() > 1;
    let filter = state.shelf.filter.filter(|g| filterable && groups.contains(g));
    let query = state.shelf.query.as_ref().map_or("", |q| &q.text);
    Shown {
        count,
        big,
        groups: if filterable { groups } else { Vec::new() },
        filter,
        found: if big { narrow(all, filter, query) } else { all },
        page: state.shelf.shown.get(session).copied().unwrap_or(PAGE),
    }
}

pub fn section(app: &App, session: &str) -> Option<El> {
    let state = state::of(app, session)?;
    let look = app.look();
    let shown = shown(state, session);
    if shown.count == 0 {
        return None;
    }
    let visible = shown.found.len().min(shown.page);
    let mut rows = col().key("rows").gap(2.0).px(8.0).pb(8.0);
    if visible == 0 {
        let none = text("Nothing matches.").font(type_::UI).color(look.c.muted_foreground);
        rows = rows.child(col().px(6.0).py(4.0).child(none));
    }
    rows = rows.children(shown.found[..visible].iter().map(|e| entry_row(app, session, e)));
    let page = |to: usize| {
        let session = session.to_string();
        move |app: &mut App| {
            app.part_mut::<State>().shelf.shown.insert(session.clone(), to);
        }
    };
    if visible > PAGE {
        rows = rows.child(foot(look, "library/less", "Show less", &lucide::MINUS).on_press(page(PAGE)));
    }
    if shown.found.len() > visible {
        rows = rows.child(foot(look, "library/more", "Load more", &lucide::PLUS).on_press(page(shown.page + PAGE)));
    }
    Some(
        col()
            .key("library")
            .child(heading(app, state, &shown))
            .children(shown.big.then(|| search(app, state)).flatten())
            .children(
                state
                    .library_error
                    .as_ref()
                    .map(|e| col().key("error").px(12.0).pb(8.0).child(error(look, e))),
            )
            .child(rows),
    )
}

fn heading(app: &App, state: &State, shown: &Shown) -> El {
    let look = app.look();
    let muted = look.c.muted_foreground;
    let mut name = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .child(text("Library").font(type_::UI).color(muted));
    if shown.count > 1 {
        name = name.child(text(shown.count.to_string()).font(COUNT).color(muted));
    }
    // Named beside the count, since the icon alone hides the pick.
    if let Some(g) = shown.filter {
        let label = text(format!("· {}", g.label())).font(type_::UI);
        name = name.child(label.color(look.c.foreground));
    }
    let mut e = row()
        .key("heading")
        .h(44.0)
        .pt(8.0)
        .px(12.0)
        .gap(2.0)
        .items_center()
        .child(name);
    if shown.big {
        let open = state.shelf.query.is_some();
        let button = tool("library/search", "Search", &hero::MAGNIFYING_GLASS, open);
        e = e.child(
            button
                .build(look)
                .help("Search")
                .checked(open)
                // Or the box would close as it lost focus, and this press open it again.
                .preserve_focus_on_press(true)
                .on_press(toggle_search),
        );
    }
    if !shown.groups.is_empty() {
        let open = app.menu(FILTER).is_some();
        let lit = open || shown.filter.is_some();
        let button = tool(FILTER, "Filter", &hero::FUNNEL, lit).menu_open(open);
        let button = button.build(look).help("Filter");
        e = e.child(button.on_press(|app: &mut App| app.open_menu(FILTER, At::Key(FILTER.into(), Side::Bottom))));
    }
    e
}

/// An icon button in the heading, in full ink while what it opens is in use.
fn tool(key: &str, name: &str, glyph: &'static Icon, active: bool) -> Button {
    let button = Button::new(key)
        .name(name)
        .icon(glyph)
        .icon_size(16.0)
        .variant(Variant::Ghost)
        .size(Size::IconXs);
    if active { button } else { button.muted() }
}

fn toggle_search(app: &mut App, tx: &mut Tx) {
    let query = &mut app.part_mut::<State>().shelf.query;
    if query.take().is_none() {
        *query = Some(TextEdit::new(""));
        tx.focus_when_shown(QUERY, false);
    }
}

fn close_search(app: &mut App) {
    app.part_mut::<State>().shelf.query = None;
}

fn search(app: &App, state: &State) -> Option<El> {
    let c = &app.look().c;
    let query = state.shelf.query.as_ref()?;
    let field = text_input(query, type_::UI)
        .key(QUERY)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(c.foreground)
        .placeholder("Search", c.muted_foreground)
        .label("Search the library")
        .no_focus_ring()
        .on_edit(|app: &mut App| {
            let query = &mut app.part_mut::<State>().shelf.query;
            query.get_or_insert_with(|| TextEdit::new(""))
        })
        .on_escape(|app: &mut App, _| close_search(app))
        .on_focus_change(|app: &mut App, on: bool, _: &mut Tx| {
            let query = &mut app.part_mut::<State>().shelf.query;
            if !on && query.as_ref().is_some_and(|q| q.text.is_empty()) {
                *query = None;
            }
        });
    let shell = row()
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(radius::LG)
        .border(1.0, if query.focused { c.ring } else { c.input })
        .fill(if app.look().dark {
            fade(c.input, 0.3)
        } else {
            rune::Color::TRANSPARENT
        })
        .focus_within_ring(3.0, 0.0, fade(c.ring, 0.5))
        .child(icon(&hero::MAGNIFYING_GLASS, 14.0).color(c.muted_foreground))
        .child(field);
    Some(col().key("search").px(12.0).pb(8.0).child(shell))
}

/// The icon's tile, filled in both modes. Its 4px corner and the row's 4px
/// inset make the row's 8px, so the two curves run parallel.
fn tile(look: &Look, glyph: El) -> El {
    row()
        .size(24.0, 24.0)
        .center()
        .radius(4.0)
        .fill(if look.dark { look.c.card } else { look.c.muted })
        .child(glyph)
}

fn hover(look: &Look) -> rune::Color {
    fade(look.var("--sidebar-accent"), 0.5)
}

fn foot(look: &Look, key: &str, label: &str, glyph: &'static Icon) -> El {
    let c = &look.c;
    let e = row()
        .key(key)
        .role("button")
        .label(label)
        .gap(8.0)
        .padding(4.0)
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Default)
        .hover_group()
        .hover_fill(hover(look))
        // The tile names its own ink, so only the words light up.
        .child(tile(look, icon(glyph, 14.0).color(c.muted_foreground)))
        .child(
            text(label)
                .font(type_::UI)
                .color(c.muted_foreground)
                .group_color(c.foreground),
        );
    focus_ring(look, e)
}

fn kind_icon(kind: Kind) -> &'static Icon {
    match kind {
        Kind::Link => &GLOBE,
        Kind::Doc => &hero::DOCUMENT_TEXT,
        // `icons` has no file-type glyphs yet; React draws Material's for the extension.
        Kind::Text | Kind::File => &hero::DOCUMENT,
        Kind::Image => &hero::PHOTO,
        Kind::Video => &hero::FILM,
    }
}

fn entry_row(app: &App, session: &str, entry: &Entry) -> El {
    let look = app.look();
    let c = &look.c;
    let name = text(entry.name.clone())
        .font(type_::UI)
        .color(look.var("--sidebar-foreground"))
        .truncate()
        .max_w_full();
    let mut words = row().grow(1.0).min_w(0.0).items_baseline().child(name);
    if let Some(place) = &entry.location {
        // The name keeps its width and this takes what is left, so a hover never cuts it.
        let place = text(place.clone())
            .font(type_::XS)
            .color(c.muted_foreground)
            .truncate()
            .ml(8.0)
            .group_opacity(0.0, 1.0);
        words = words.child(row().grow(1.0).min_w(0.0).clip_x().child(place));
    }
    let mut e = row()
        .key(format!("library/{}", entry.key))
        .role("button")
        .label(format!("Open {}", entry.name))
        .gap(8.0)
        .padding(4.0)
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Default)
        .hover_group()
        .hover_fill(hover(look))
        .child(tile(look, icon(kind_icon(entry.kind), 14.0).color(c.muted_foreground)))
        .child(words);
    if entry.pinned {
        let pin = icon(&PINNED, 12.0).color(c.muted_foreground);
        e = e.child(pin.role("img").label("Pinned"));
    }
    let (session, pressed, key) = (session.to_string(), entry.clone(), entry.key.clone());
    focus_ring(look, e)
        .on_press(move |app: &mut App, tx: &mut Tx| open(app, &session, &pressed, tx))
        .on_secondary_press(move |app: &mut App, at: PointerPress, _: &mut Tx| {
            app.open_menu(menu_id(&key), At::Point(at.x, at.y));
        })
}

fn open(app: &mut App, session: &str, entry: &Entry, tx: &mut Tx) {
    let mods = tx.mods();
    let away = mods.cmd || mods.ctrl;
    if entry.kind == Kind::Link {
        if away {
            if let Err(e) = tx.open_url(&entry.target) {
                log::warn!("could not open a link: {e:?}");
            }
        } else {
            app.act(Action::OpenUrl(entry.target.clone()), tx);
        }
    } else if is_markdown(&entry.target) && !away {
        state::open_doc(app, session, Some(&entry.key));
    } else {
        let file = Action::OpenFile {
            session: session.into(),
            path: entry.target.clone(),
            line: None,
        };
        app.act(file, tx);
    }
}

/// Names an entry's menu.
pub fn menu_id(key: &str) -> String {
    format!("library/menu/{key}")
}

/// Draws whichever of the section's menus is open.
pub fn float(app: &App) {
    let Some(open) = app.menu.as_ref() else { return };
    let state = state(app);
    let menu = if open.id == FILTER {
        let shown = shown(state, "");
        let line = |to: Option<Group>| {
            let (label, glyph) = to.map_or(("All", &hero::SQUARES2_X2), |g| (g.label(), group_icon(g)));
            Item::new(label)
                .icon(glyph)
                .quiet_icon()
                .checked(shown.filter == to)
                .on_select(move |app: &mut App, _: &mut Tx| app.part_mut::<State>().shelf.filter = to)
        };
        let lines = std::iter::once(None).chain(shown.groups.iter().copied().map(Some));
        Menu::new(FILTER, open.at.clone(), lines.map(|g| line(g).into()).collect())
            .width(160.0)
            .align_end()
            // Focus back on the button would draw its tooltip, as if a filter were still being picked.
            .leave_focus()
    } else {
        let key = open.id.strip_prefix("library/menu/");
        let all = entries(&state.library);
        let Some(entry) = key.and_then(|key| all.into_iter().find(|e| e.key == key)) else {
            return;
        };
        Menu::new(open.id.clone(), open.at.clone(), entry_menu(entry))
            .width(176.0)
            .context()
    };
    let menu = menu.ui_text();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

fn entry_menu(entry: Entry) -> Vec<Line<App>> {
    let Entry { key, pinned, .. } = entry;
    let (label, glyph) = if pinned {
        ("Unpin", &lucide::PIN_OFF)
    } else {
        ("Pin", &lucide::PIN)
    };
    let item = key.strip_prefix("item:").map(str::to_string);
    let pin = Item::new(label)
        .icon(glyph)
        .on_select(move |app: &mut App, _: &mut Tx| state::pin(app, &key, !pinned));
    let label = if entry.kind == Kind::Link {
        "Copy link"
    } else {
        "Copy path"
    };
    let copy = Item::new(label)
        .icon(&lucide::COPY)
        .on_select(move |_: &mut App, tx: &mut Tx| tx.copy(entry.target.clone()));
    let mut lines = vec![pin.into(), copy.into()];
    if let Some(id) = item.filter(|_| entry.filed) {
        let remove = Item::new("Remove").icon(&lucide::TRASH2).danger();
        lines.push(
            remove
                .on_select(move |app: &mut App, _: &mut Tx| state::remove_item(app, &id))
                .into(),
        );
    }
    lines
}

const fn group_icon(group: Group) -> &'static Icon {
    match group {
        Group::Docs => &hero::DOCUMENT_TEXT,
        Group::Links => &GLOBE,
        Group::Images => &hero::PHOTO,
        Group::Videos => &hero::FILM,
        Group::Files => &hero::PAPER_CLIP,
    }
}
