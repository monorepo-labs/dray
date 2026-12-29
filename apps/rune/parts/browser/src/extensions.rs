//! The extensions installed: Settings' list of them, with a field for a store link, and the browser
//! bar's menu, whose popup comes up under it. A plain stand-in until it is designed.

use rune::{Align, El, Side, TextEdit, Tx, col, icon, row};
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Button, Entry, Item, SHADOW_MD, Size, Variant, input, popover_surface, shadows, switch};
use ui_base::theme::Theme;
use ui_base::{App, Reply, error_text, radius, type_};
use ui_settings_rows::{CancelOrConfirm, CardRow, ConfirmOrKeep, IconTile, Section, card};

use crate::calls::web;
use crate::chrome::{float_menu, picker};
use crate::engine;
use crate::icons::favicon;
use crate::web::{Tab, Web};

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
    pub link: TextEdit,
    pub review: Option<Review>,
    /// A download, or a change to the list, is on its way.
    pub busy: bool,
    pub error: Option<String>,
    pub removing: Option<String>,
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

fn change(app: &mut App, cmd: &'static str, args: Value) {
    if std::mem::replace(&mut adding(app).busy, true) {
        return;
    }
    adding(app).error = None;
    app.call(cmd, args, |app, reply, _| {
        let adding = adding(app);
        adding.busy = false;
        match reply {
            Ok(_) => land(app, reply),
            Err(e) => adding.error = Some(error_text(&e)),
        }
    });
}

fn fetch(app: &mut App) {
    let link = adding(app).link.text.trim().to_string();
    if link.is_empty() || std::mem::replace(&mut adding(app).busy, true) {
        return;
    }
    adding(app).error = None;
    app.call(
        "browser_extension_fetch",
        json!({ "link": link }),
        move |app, reply, _| {
            let adding = adding(app);
            adding.busy = false;
            // Another was typed since, or the page was left.
            if adding.link.text.trim() != link {
                return leave(app);
            }
            match reply.map(|review| Review::deserialize(&review).ok()) {
                Ok(review) => adding.review = review,
                Err(e) => adding.error = Some(error_text(&e)),
            }
        },
    );
}

fn leave(app: &mut App) {
    *adding(app) = Adding::default();
    app.call("browser_extension_leave", json!({}), |_, _, _| {});
}

fn tile(app: &App, look: &Theme, url: Option<&String>) -> El {
    let mark = favicon(app, url.map_or("", String::as_str), look.c.foreground);
    IconTile::new(mark).build(look)
}

/// Settings' list.
pub fn section(app: &App) -> El {
    let look = app.look();
    let (none, unread) = (Adding::default(), Web::default());
    let adding_ = app.part::<Adding>().unwrap_or(&none);
    let w = app.part::<Web>().unwrap_or(&unread);
    let top = match &adding_.review {
        Some(review) => asks(app, look, review, adding_.busy),
        None => link(look, adding_),
    };
    let rows = w.extensions.iter().map(|e| installed(app, look, e, adding_));
    let visit = crate::start::unseen("extensions/visit").on_unmount(|app: &mut App, _: &mut Tx| leave(app));
    let list = card(look, std::iter::once(top).chain(rows));
    col()
        .child(Section::new("Extensions").child(list).build(look))
        .child(visit)
}

fn link(look: &Theme, adding_: &Adding) -> El {
    let field = input(look, FIELD, &adding_.link, "Chrome Web Store link", |field| {
        field
            .label("Chrome Web Store link")
            .font(type_::UI)
            .on_edit(|app: &mut App| &mut adding(app).link)
            .on_submit(|app: &mut App, _| fetch(app))
    });
    let add = Button::new("extensions/fetch")
        .label(if adding_.busy { "Adding…" } else { "Add" })
        .font(type_::medium(type_::UI))
        .disabled(adding_.busy || adding_.link.text.trim().is_empty())
        .build(look)
        .on_press(|app: &mut App| fetch(app));
    let line = row()
        .gap(8.0)
        .items_center()
        .child(field.grow(1.0).min_w(0.0))
        .child(add);
    col()
        .key("extensions/add")
        .padding(8.0)
        .gap(4.0)
        .child(line)
        .children(adding_.error.as_ref().map(|why| {
            let words = rune::text(why.clone()).font(type_::XS).color(look.c.destructive);
            row().px(4.0).child(words.wrap().shrink())
        }))
}

/// What the extension may do, and yes or no to it.
fn asks(app: &App, look: &Theme, review: &Review, busy: bool) -> El {
    let title = format!("{} {}", review.name, review.version);
    let row = CardRow::new(title)
        .icon(tile(app, look, review.icon.as_ref()))
        .wrap_title();
    let row = review.access.iter().fold(row, |row, access| row.detail(access.clone()));
    let verb = if review.replaces { "Update" } else { "Install" };
    if !review.works {
        let close = Button::new("extensions/ask/cancel")
            .label("Cancel")
            .variant(Variant::Ghost)
            .size(Size::Sm);
        let close = close.build(look).on_press(|app: &mut App| leave(app));
        return row.detail("This extension can't run here").child(close).build(look);
    }
    let token = review.token.clone();
    let yes = move |app: &mut App, _: &mut Tx| {
        *adding(app) = Adding::default();
        change(app, "browser_extension_add", json!({ "token": token }));
    };
    let ask = CancelOrConfirm::new("extensions/ask", verb).harmless().busy(busy);
    row.asking(true)
        .child(ask.build(look, yes, |app, _| leave(app)))
        .build(look)
}

fn installed(app: &App, look: &Theme, e: &Extension, adding_: &Adding) -> El {
    let key = |what: &str| format!("extensions/{}/{what}", e.id);
    let row = CardRow::new(e.name.clone())
        .icon(tile(app, look, e.icon.as_ref()))
        .detail(if e.broken {
            "Its files changed on the disk".into()
        } else {
            e.version.clone()
        });
    let id = e.id.clone();
    if adding_.removing.as_ref() == Some(&e.id) {
        let yes = move |app: &mut App, _: &mut Tx| {
            adding(app).removing = None;
            change(app, "browser_extension_remove", json!({ "id": id }));
        };
        let ask = ConfirmOrKeep::new(key("ask"), format!("Remove {}", e.name), format!("Keep {}", e.name));
        return row
            .child(ask.build(look, yes, |app, _| adding(app).removing = None))
            .build(look);
    }
    let (on, of) = (e.on, id.clone());
    let flip = move |app: &mut App| change(app, "browser_extension_set", json!({ "id": of, "on": !on }));
    let remove = Button::new(key("remove"))
        .name(format!("Remove {}", e.name))
        .icon(&lucide::TRASH2)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(look)
        .on_press(move |app: &mut App| adding(app).removing = Some(id.clone()));
    let name = format!("Turn on {}", e.name);
    row.child(switch(look, &key("on"), &name, on).on_press(flip))
        .child(remove)
        .build(look)
}

/// The bar's button: every extension that is on, and the options of those that have some. The
/// popup of the one picked comes up under it.
pub fn menu(app: &App, look: &Theme, w: &Web, session: &str, tab: Option<&Tab>) -> Option<El> {
    let on: Vec<&Extension> = w.extensions.iter().filter(|e| e.on && !e.broken).collect();
    if on.is_empty() {
        return None;
    }
    let id = format!("browser/{session}/extensions");
    let pick = |label: String, cmd: &'static str, args: Value| {
        Item::new(label).on_select(move |app: &mut App, _: &mut Tx| {
            app.call(cmd, args.clone(), move |_, reply, _| {
                if let Err(e) = reply {
                    log::warn!("{cmd}: {}", error_text(&e));
                }
            });
        })
    };
    float_menu(app, &id, || {
        let clicks = on.iter().map(|e| {
            let args = json!({ "sessionId": session, "id": e.id });
            pick(e.name.clone(), "browser_extension_click", args)
                .lead(favicon(app, e.icon.as_deref().unwrap_or_default(), look.c.foreground))
                .into()
        });
        let options = on.iter().filter_map(|e| {
            let args = json!({ "sessionId": session, "url": e.options.as_ref()? });
            Some(pick(format!("{} options", e.name), "browser_extension_options", args).into())
        });
        let options: Vec<Entry<App>> = options.collect();
        let line = (!options.is_empty()).then_some(Entry::Separator);
        clicks.chain(line).chain(options).collect()
    });
    popup(app, session, &id);
    let glyph = icon(&dray::PLUGIN, 14.0).color(look.c.foreground);
    Some(picker(
        look,
        &id,
        "Extensions",
        "Extensions".into(),
        false,
        tab.is_none(),
        glyph,
    ))
}

/// The popup, under the button at `anchor`.
fn popup(app: &App, session: &str, anchor: &str) {
    let Some(page) = engine::popup(app)
        .filter(|on| *on == session)
        .and_then(|_| engine::popup_view(app))
    else {
        return;
    };
    let frame = popover_surface(app.look(), shadows(col(), SHADOW_MD))
        .key("extension-popup/frame")
        .clip_rounded(radius::LG)
        .child(page)
        .modal_tx(true, |app: &mut App, _: &mut Tx| engine::close_popup(app))
        .anchored_fit(anchor, Side::Bottom, Align::End, 4.0);
    app.float(|layer| layer.push(frame));
}
