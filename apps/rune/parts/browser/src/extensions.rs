//! The extensions installed: Settings' list of them, with a dialog for a store link, and a page for
//! each; and in the browser bar the pinned ones, the menu of all and, on an extension's page in the
//! store, the button that adds it. A popup comes up under its extension's icon.

use rune::{Align, El, Side, TextEdit, Tx, col, icon, row, text};
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::format::format_bytes;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{
    At, Button, Dialog, Entry, Item, Menu, SHADOW_MD, Size, Variant, input, menu_trigger, popover_surface, shadows,
    switch,
};
use ui_base::theme::Theme;
use ui_base::{Action, App, Reply, error_text, radius, type_};
use ui_pages::extensions::{STORE, page_in_store, store_page};
use ui_settings_rows::{
    CancelOrConfirm, CardRow, ConfirmOrKeep, IconTile, LinkRow, Section, SettingRow, card, header_lead,
};

use crate::calls::{self, web};
use crate::chrome::{mark_button, picker};
use crate::engine;
use crate::glyphs::PUZZLE;
use crate::icons;
use crate::web::{Tab, Web};

#[cfg(test)]
#[path = "extension_tests.rs"]
mod tests;

const FIELD: &str = "extensions/link";

/// One installed, as `browser_extensions` lists it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub icon: Option<String>,
    pub on: bool,
    pub options: Option<String>,
    pub broken: bool,
    pub access: Vec<String>,
    pub size: u64,
    pub pinned: bool,
}

/// One downloaded, and what it asks for.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Review {
    pub token: String,
    pub name: String,
    pub version: String,
    pub icon: Option<String>,
    pub access: Vec<String>,
    pub works: bool,
    pub replaces: bool,
}

/// The one being added, and the one asked about.
#[derive(Default)]
pub struct Adding {
    /// The dialog for a link is up.
    pub pasting: bool,
    pub link: TextEdit,
    pub review: Option<Review>,
    /// A download, or a change to the list, is on its way.
    pub busy: bool,
    /// Counts what was asked and left, so that a late answer to an older one is known for that.
    turn: u64,
    pub error: Option<String>,
    pub removing: Option<String>,
    /// The session whose browser bar adds it, or `None` for Settings.
    pub at: Option<String>,
    /// The one whose page Settings shows.
    pub details: Option<String>,
}

fn adding(app: &mut App) -> &mut Adding {
    app.part_mut::<Adding>()
}

/// Reads what is installed.
pub fn read(app: &mut App) {
    app.call("browser_extensions", json!({}), |app, reply, _| land(app, reply));
}

fn land(app: &mut App, reply: Reply) {
    match reply {
        Ok(list) => web(app).extensions = Vec::deserialize(&list).unwrap_or_default(),
        Err(e) => log::debug!("browser_extensions: {}", error_text(&e)),
    }
}

/// Takes the turn, unless something else has it.
fn start(app: &mut App) -> Option<u64> {
    let now = adding(app);
    if std::mem::replace(&mut now.busy, true) {
        return None;
    }
    (now.error, now.turn) = (None, now.turn + 1);
    Some(now.turn)
}

/// Whether what took `turn` is still what the reader waits for. It is done either way.
fn ended(app: &mut App, turn: u64) -> bool {
    let now = adding(app);
    let current = now.turn == turn;
    now.busy &= !current;
    current
}

/// Changes the list, from the browser bar of session `at` or from Settings.
fn change(app: &mut App, cmd: &'static str, args: Value, at: Option<String>) {
    let Some(turn) = start(app) else { return };
    app.call(cmd, args, move |app, reply, _| changed(app, turn, cmd, at, reply));
}

fn changed(app: &mut App, turn: u64, cmd: &str, at: Option<String>, reply: Reply) {
    let current = ended(app, turn);
    let why = match reply {
        Ok(list) => {
            if current && cmd == "browser_extension_add" {
                leave_question(app);
            }
            return land(app, Ok(list));
        }
        Err(e) => error_text(&e),
    };
    match at {
        _ if !current => {}
        None => adding(app).error = Some(why),
        Some(session) => {
            leave_question(app);
            web(app).errors.insert(session, why);
        }
    }
    read(app);
}

/// Downloads the one `link` names, and asks about it in `at`.
fn fetch(app: &mut App, link: String, at: Option<String>) {
    if link.is_empty() {
        return;
    }
    let Some(turn) = start(app) else { return };
    let now = adding(app);
    (now.review, now.at) = (None, at.clone());
    if let Some(session) = &at {
        web(app).errors.remove(session);
    }
    app.call(
        "browser_extension_fetch",
        json!({ "link": link }),
        move |app, reply, _| fetched(app, turn, &link, at, reply),
    );
}

fn fetched(app: &mut App, turn: u64, link: &str, at: Option<String>, reply: Reply) {
    let current = ended(app, turn);
    let now = adding(app);
    // What is asked for now has a download of its own, which this one's end is not to take.
    if !current && (now.busy || now.review.is_some()) {
        return;
    }
    // Another was typed since, or the page or the dialog was left.
    if !current || now.at != at || at.is_none() && !(now.pasting && now.link.text.trim() == link) {
        return forget(app);
    }
    match (reply.map(|review| Review::deserialize(&review).ok()), at) {
        (Ok(review), _) => now.review = review,
        (Err(e), None) => now.error = Some(error_text(&e)),
        (Err(e), Some(session)) => {
            now.at = None;
            web(app).errors.insert(session, error_text(&e));
        }
    }
}

fn fetch_typed(app: &mut App) {
    let link = adding(app).link.text.trim().to_string();
    fetch(app, link, None);
}

/// Forgets what was being added, and the download that waited on a yes.
fn leave(app: &mut App) {
    let now = adding(app);
    *now = Adding {
        details: now.details.take(),
        turn: now.turn + 1,
        ..Adding::default()
    };
    forget(app);
}

/// The question was answered: what was pasted for it goes, and where it was asked.
fn leave_question(app: &mut App) {
    let now = adding(app);
    (now.pasting, now.link, now.at) = (false, TextEdit::default(), None);
}

fn forget(app: &mut App) {
    app.call("browser_extension_leave", json!({}), |_, _, _| {});
}

/// Settings goes: what was typed or asked there goes with it.
fn left_settings(app: &mut App) {
    adding(app).details = None;
    if adding(app).at.is_none() {
        leave(app);
    }
}

fn tile(app: &App, look: &Theme, url: Option<&str>) -> El {
    IconTile::new(icons::extension(app, url, 20.0, look.c.foreground)).build(look)
}

fn quietly(app: &mut App, cmd: &'static str, args: Value) {
    app.call(cmd, args, move |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("{cmd}: {}", error_text(&e));
        }
    });
}

/// Opens a page in Dray's browser, off Settings.
fn visit(app: &mut App, url: &str, tx: &mut Tx) {
    let session = calls::from_settings(app, tx);
    calls::visit(app, &crate::main(&session), url, true, None);
}

/// A row that opens one of an extension's pages, or the store's.
fn link_to(key: String, icon: El, title: &str, open: impl Fn(&mut App, &mut Tx) + 'static, look: &Theme) -> El {
    LinkRow::new(key, icon, title).build(look).on_press(open)
}

fn glyph_tile(look: &Theme, glyph: &'static rune::Icon) -> El {
    IconTile::new(glyph).build(look)
}

/// Settings' list.
pub fn section(app: &App) -> El {
    let look = app.look();
    let (none, unread) = (Adding::default(), Web::default());
    let adding_ = app.part::<Adding>().unwrap_or(&none);
    let w = app.part::<Web>().unwrap_or(&unread);
    let paste = Button::new("extensions/paste")
        .label("Paste a link")
        .icon(&lucide::PLUS)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .muted()
        .build(look)
        .pl(9.0)
        .on_press(|app: &mut App| {
            let now = adding(app);
            (now.pasting, now.at, now.review, now.error) = (true, None, None, None);
        });
    if adding_.pasting {
        dialog(app, look, adding_);
    }
    let store = link_to(
        "extensions/store".into(),
        glyph_tile(look, &dray::GLOBE),
        "Chrome Web Store",
        |app, tx| visit(app, STORE, tx),
        look,
    );
    let rows = w
        .extensions
        .iter()
        .map(|e| installed(app, look, e, adding_).key(format!("extensions/{}", e.id)));
    let list = card(look, std::iter::once(store).chain(rows));
    let error = adding_.error.as_ref().filter(|_| !adding_.pasting);
    let list = Section::new("Extensions").action(paste).child(list).build(look);
    col().gap(4.0).child(list).children(error.map(|why| wrong(look, why)))
}

/// Told as Settings' tab goes, whichever of its pages was up.
pub fn watch() -> El {
    crate::start::unseen("extensions/visit").on_unmount(|app: &mut App, _: &mut Tx| left_settings(app))
}

/// The page of the extension picked, in the tab's place.
pub fn details(app: &App) -> Option<El> {
    let look = app.look();
    let now = app.part::<Adding>()?;
    let id = now.details.as_ref()?;
    let e = app.part::<Web>()?.extensions.iter().find(|e| e.id == *id)?;
    let key = |what: &str| format!("extensions/{id}/{what}");
    header_lead(
        Button::new("extensions/back")
            .name("Back")
            .icon(&lucide::ARROW_LEFT)
            .icon_size(14.0)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .build(look)
            .on_press(|app: &mut App| {
                let now = adding(app);
                (now.details, now.removing) = (None, None);
            }),
    );
    let top = CardRow::new(e.name.clone()).icon(tile(app, look, e.icon.as_deref()));
    let top = if e.broken { top.detail(CHANGED) } else { top };
    let top = top.child(on_switch(look, e, &key("on"))).build(look);
    let said = |what: &str, words: String| {
        let words = text(words).font(type_::UI).color(look.c.muted_foreground);
        SettingRow::new(key(what), what).child(words.pr(4.0)).build(look)
    };
    let pin = SettingRow::new(key("Pin"), "Pin to browser bar")
        .on_label({
            let (id, on) = (id.clone(), !e.pinned);
            move |app, _| pin(app, &id, on)
        })
        .child(switch(look, &key("pinned"), "Pin to browser bar", e.pinned).on_press({
            let (id, on) = (id.clone(), !e.pinned);
            move |app: &mut App| pin(app, &id, on)
        }))
        .build(look);
    let version = (!e.version.is_empty()).then(|| said("Version", e.version.clone()));
    let about = [Some(top), version, Some(said("Size", format_bytes(e.size))), Some(pin)];
    let access = e
        .access
        .iter()
        .map(|may| CardRow::new(may.clone()).wrap_title().build(look));
    let options = e.options.clone().filter(|_| e.on && !e.broken).map(|url| {
        let open = move |app: &mut App, tx: &mut Tx| {
            let session = calls::from_settings(app, tx);
            quietly(
                app,
                "browser_extension_options",
                json!({ "sessionId": session, "url": url }),
            );
        };
        link_to(
            key("options"),
            glyph_tile(look, &lucide::SLIDERS_HORIZONTAL),
            "Options",
            open,
            look,
        )
    });
    let page = page_in_store(id);
    let store = link_to(
        key("store"),
        glyph_tile(look, &dray::GLOBE),
        "Chrome Web Store",
        move |app, tx| visit(app, &page, tx),
        look,
    );
    let gone = id.clone();
    let remove = SettingRow::new(key("Remove"), "Remove extension");
    let remove = if now.removing.as_ref() == Some(id) {
        remove.child(CancelOrConfirm::new(key("ask"), "Remove").build(
            look,
            move |app, _| remove_now(app, &gone),
            |app, _| adding(app).removing = None,
        ))
    } else {
        let button = Button::new(key("remove"))
            .label("Remove")
            .variant(Variant::Outline)
            .size(Size::Sm)
            .build(look)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                CancelOrConfirm::focus(tx, &format!("extensions/{gone}/ask"));
                adding(app).removing = Some(gone.clone());
            });
        remove.child(button)
    };
    let access = (!e.access.is_empty()).then(|| Section::new("Access").child(card(look, access)).build(look));
    Some(
        col()
            .gap(16.0)
            .child(card(look, about.into_iter().flatten()))
            .children(access)
            .child(card(look, options.into_iter().chain([store, remove.build(look)])))
            .children(now.error.as_ref().map(|why| wrong(look, why))),
    )
}

const CHANGED: &str = "Its files changed on the disk";

fn wrong(look: &Theme, why: &str) -> El {
    let words = text(why.to_string()).font(type_::XS).color(look.c.destructive);
    row().px(4.0).child(words.wrap().shrink())
}

fn pin(app: &mut App, id: &str, on: bool) {
    app.call(
        "browser_extension_pin",
        json!({ "id": id, "on": on }),
        |app, reply, _| land(app, reply),
    );
}

fn remove_now(app: &mut App, id: &str) {
    adding(app).removing = None;
    change(app, "browser_extension_remove", json!({ "id": id }), None);
}

fn on_switch(look: &Theme, e: &Extension, key: &str) -> El {
    let (id, on) = (e.id.clone(), !e.on);
    switch(look, key, &format!("Turn on {}", e.name), e.on).on_press(move |app: &mut App| {
        if adding(app).busy {
            return;
        }
        // Read again on a refusal, which puts it back.
        web(app)
            .extensions
            .iter_mut()
            .filter(|e| e.id == id)
            .for_each(|e| e.on = on);
        change(app, "browser_extension_set", json!({ "id": id, "on": on }), None);
    })
}

/// Where a store link is pasted, and then what its extension asks for.
fn dialog(app: &App, look: &Theme, now: &Adding) {
    let review = now.review.as_ref().filter(|_| now.at.is_none());
    let dialog = Dialog::new("extensions/dialog", "Paste a link").width(440.0).no_cross();
    let dialog = match review {
        // A row has its own padding, and the dialog's edge is where its words start.
        Some(review) => {
            let (row, buttons) = question(app, look, review, now.busy);
            let row = row.build(look).key("extensions/asks").mx(-8.0);
            dialog.child(row).footer([buttons])
        }
        None => link(look, dialog, now),
    };
    app.float(|layer| dialog.build(look, layer, |app: &mut App, _: &mut Tx| leave(app)));
}

fn link(look: &Theme, dialog: Dialog, now: &Adding) -> Dialog {
    let field = input(look, FIELD, &now.link, "Chrome Web Store link", |field| {
        field
            .label("Chrome Web Store link")
            .font(type_::UI)
            .autofocus()
            .on_edit(|app: &mut App| &mut adding(app).link)
            .on_submit(|app: &mut App, _| fetch_typed(app))
    });
    let cancel = Button::new("extensions/cancel").label("Cancel").variant(Variant::Ghost);
    let add = Button::new("extensions/fetch")
        .label(if now.busy { "Adding…" } else { "Add" })
        .disabled(now.busy || now.link.text.trim().is_empty());
    let field = col()
        .key("extensions/add")
        .gap(4.0)
        .child(field)
        .children(now.error.as_ref().map(|why| wrong(look, why)));
    dialog.child(field).footer([
        cancel.build(look).on_press(|app: &mut App| leave(app)),
        add.build(look).on_press(|app: &mut App| fetch_typed(app)),
    ])
}

/// What the extension may do, and yes or no to it, in one row.
fn asks(app: &App, look: &Theme, review: &Review, busy: bool) -> El {
    let (row, buttons) = question(app, look, review, busy);
    row.asking(review.works).child(buttons).build(look)
}

fn question(app: &App, look: &Theme, review: &Review, busy: bool) -> (CardRow, El) {
    let title = format!("{} {}", review.name, review.version);
    let row = CardRow::new(title)
        .icon(tile(app, look, review.icon.as_deref()))
        .wrap_title();
    let row = review.access.iter().fold(row, |row, access| row.detail(access.clone()));
    let verb = if review.replaces { "Update" } else { "Install" };
    if !review.works {
        let close = Button::new("extensions/ask/cancel")
            .label("Cancel")
            .variant(Variant::Ghost)
            .size(Size::Sm);
        let close = close.build(look).on_press(|app: &mut App| leave(app));
        return (row.detail("This extension can't run here"), close);
    }
    let token = review.token.clone();
    let yes = move |app: &mut App, _: &mut Tx| {
        let now = adding(app);
        (now.review, now.busy) = (None, false);
        let at = now.at.clone();
        change(app, "browser_extension_add", json!({ "token": token }), at);
    };
    let ask = CancelOrConfirm::new("extensions/ask", verb).harmless().busy(busy);
    (row, ask.build(look, yes, |app, _| leave(app)))
}

fn installed(app: &App, look: &Theme, e: &Extension, adding_: &Adding) -> El {
    let key = |what: &str| format!("extensions/{}/{what}", e.id);
    let row = CardRow::new(e.name.clone())
        .icon(tile(app, look, e.icon.as_deref()))
        .detail(if e.broken { CHANGED.into() } else { e.version.clone() });
    let id = e.id.clone();
    if adding_.removing.as_ref() == Some(&e.id) {
        let ask = ConfirmOrKeep::new(key("ask"), format!("Remove {}", e.name), format!("Keep {}", e.name));
        let yes = move |app: &mut App, _: &mut Tx| remove_now(app, &id);
        return row
            .child(ask.build(look, yes, |app, _| adding(app).removing = None))
            .build(look);
    }
    let menu = key("more");
    let anchor = menu.clone();
    let more = Button::new(menu.clone())
        .name(format!("More for {}", e.name))
        .icon(&lucide::ELLIPSIS)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .menu_open(app.menu(&menu).is_some())
        .build(look);
    let more = menu_trigger(more, move |app: &mut App, _| {
        app.open_menu(anchor.clone(), At::Key(anchor.clone(), Side::Bottom))
    });
    if let Some(open) = app.menu(&menu) {
        let gone = id.clone();
        let details = Item::new("Details").on_select(move |app: &mut App, _: &mut Tx| {
            adding(app).details = Some(id.clone());
        });
        let remove = Item::new("Remove").on_select(move |app: &mut App, _: &mut Tx| {
            adding(app).removing = Some(gone.clone());
        });
        let menu = Menu::new(menu, open.at.clone(), vec![details.into(), remove.into()])
            .width(128.0)
            .align_end()
            .ui_text();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    row.child(on_switch(look, e, &key("on"))).child(more).build(look)
}

fn running(w: &Web) -> impl Iterator<Item = &Extension> {
    w.extensions.iter().filter(|e| e.on && !e.broken)
}

fn menu_key(session: &str) -> String {
    format!("browser/{session}/extensions")
}

fn pin_key(session: &str, id: &str) -> String {
    format!("browser/{session}/extension/{id}")
}

/// Runs what a press on the extension's icon does, which is to put its popup up for most.
fn click(app: &mut App, session: &str, id: &str) {
    web(app).popup_of = Some(id.into());
    quietly(
        app,
        "browser_extension_click",
        json!({ "sessionId": session, "id": id }),
    );
}

/// The pinned ones' icons, each a button of its own.
pub fn pinned(app: &App, look: &Theme, w: &Web, session: &str, tab: Option<&Tab>) -> Vec<El> {
    let button = |e: &Extension| {
        let mark = icons::extension(app, e.icon.as_deref(), 16.0, look.c.foreground);
        let (session, id) = (session.to_string(), e.id.clone());
        let key = pin_key(&session, &id);
        mark_button(look, &key, &e.name, e.name.clone(), false, tab.is_none(), mark)
            .on_press(move |app: &mut App| click(app, &session, &id))
    };
    running(w).filter(|e| e.pinned).map(button).collect()
}

/// What the bar's menu holds with none on: how that is, and where to change it.
fn none_on(look: &Theme, w: &Web, session: &str) -> Entry<App> {
    let button = |what: &str, label: &str| {
        Button::new(format!("{}/{what}", menu_key(session)))
            .label(label)
            .variant(Variant::Outline)
            .size(Size::Sm)
            .build(look)
    };
    let store = w.extensions.is_empty().then(|| {
        let of = crate::main(session);
        button("store", "Store").on_press(move |app: &mut App| {
            app.menu = None;
            calls::visit(app, &of, STORE, true, None);
        })
    });
    let manage = button("manage", "Manage extensions").on_press(|app: &mut App, tx: &mut Tx| {
        app.menu = None;
        app.act(Action::OpenSettings("browser"), tx);
    });
    let words = match store {
        Some(_) => "No extensions installed",
        None => "All extensions are off",
    };
    let words = text(words).font(type_::UI).color(look.var("--popover-foreground"));
    Entry::El(
        col()
            .padding(8.0)
            .gap(8.0)
            .child(words)
            .child(row().gap(8.0).children(store).child(manage)),
    )
}

/// The bar's button: every extension that is on, with its pin, and the options of those that have
/// some. With none on it needs no page to act on.
pub fn menu(app: &App, look: &Theme, w: &Web, session: &str, tab: Option<&Tab>) -> El {
    let none = running(w).next().is_none();
    let id = menu_key(session);
    if let Some(open) = app.menu(&id) {
        // Not the bar's own, which goes with the page under it.
        let look = app.look();
        let clicks = running(w).map(|e| {
            let (of, picked) = (session.to_string(), e.id.clone());
            let (name, glyph) = if e.pinned {
                (format!("Unpin {}", e.name), &lucide::PIN_FILLED)
            } else {
                (format!("Pin {}", e.name), &lucide::PIN)
            };
            let (id, on) = (e.id.clone(), !e.pinned);
            let pin = Button::new(format!("{}/pin", pin_key(session, &e.id)))
                .name(name)
                .icon(glyph)
                .variant(Variant::Ghost)
                .size(Size::IconXs)
                .build(look)
                .on_press(move |app: &mut App| pin(app, &id, on));
            Item::new(e.name.clone())
                .lead(icons::extension(app, e.icon.as_deref(), 14.0, look.c.foreground))
                .truncate()
                .trail(pin)
                .on_select(move |app: &mut App, _: &mut Tx| click(app, &of, &picked))
                .into()
        });
        let options = running(w).filter_map(|e| {
            let args = json!({ "sessionId": session, "url": e.options.as_ref()? });
            let open = move |app: &mut App, _: &mut Tx| quietly(app, "browser_extension_options", args.clone());
            Some(
                Item::new(format!("{} options", e.name))
                    .truncate()
                    .on_select(open)
                    .into(),
            )
        });
        let options: Vec<Entry<App>> = options.collect();
        let line = (!options.is_empty()).then_some(Entry::Separator);
        let empty = none.then(|| none_on(look, w, session));
        let entries = clicks.chain(line).chain(options).chain(empty).collect();
        let menu = Menu::new(&id, open.at.clone(), entries)
            .ui_text()
            .align_end()
            .auto_width()
            .max_width(256.0);
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    popup(app, w, session);
    let glyph = icon(&PUZZLE, 14.0).color(look.c.foreground);
    let off = tab.is_none() && !none;
    picker(look, &id, "Extensions", "Extensions".into(), false, off, glyph)
}

/// The popup, under the icon it is of, or the menu where that isn't pinned.
fn popup(app: &App, w: &Web, session: &str) {
    let Some(page) = engine::popup(app)
        .filter(|on| *on == session)
        .and_then(|_| engine::popup_view(app))
    else {
        return;
    };
    let of = running(w).find(|e| e.pinned && w.popup_of.as_ref() == Some(&e.id));
    let anchor = of.map_or_else(|| menu_key(session), |e| pin_key(session, &e.id));
    let frame = popover_surface(app.look(), shadows(col(), SHADOW_MD))
        .key("extension-popup/frame")
        .clip_rounded(radius::LG)
        .child(page)
        .modal_tx(true, |app: &mut App, _: &mut Tx| engine::close_popup(app))
        .anchored_fit(anchor, Side::Bottom, Align::End, 4.0);
    app.float(|layer| layer.push(frame));
}

/// On an extension's page in the store, the button that adds it, and under it what it asks for. In
/// the bar and not in the page, where an agent could press it.
pub fn offer(app: &App, look: &Theme, w: &Web, session: &str, tab: Option<&Tab>) -> Option<El> {
    let url = &tab?.url;
    let id = store_page(url)?;
    if w.extensions.iter().any(|e| e.id == id) {
        return None;
    }
    let none = Adding::default();
    let now = app.part::<Adding>().unwrap_or(&none);
    let here = now.at.as_deref() == Some(session);
    let key = format!("browser/{session}/add-extension");
    if let Some(review) = now.review.as_ref().filter(|_| here) {
        let frame = popover_surface(app.look(), shadows(col(), SHADOW_MD))
            .key("extension-add/frame")
            .w(440.0)
            .radius(radius::LG)
            .child(asks(app, app.look(), review, now.busy))
            .modal_tx(true, |app: &mut App, _: &mut Tx| leave(app))
            // The page moved on under the question.
            .on_unmount(|app: &mut App, _: &mut Tx| {
                if adding(app).review.is_some() {
                    leave(app);
                }
            })
            .anchored_fit(key.clone(), Side::Bottom, Align::End, 4.0);
        app.float(|layer| layer.push(frame));
    }
    let (of, link) = (session.to_string(), page_in_store(&id));
    let add = Button::new(key)
        .label(if here && now.busy { "Adding…" } else { "Add to Dray" })
        .size(Size::Xs)
        .disabled(now.busy)
        .build(look)
        .on_press(move |app: &mut App| fetch(app, link.clone(), Some(of.clone())));
    Some(row().px(4.0).child(add))
}
