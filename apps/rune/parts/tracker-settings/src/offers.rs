//! `TrackerOffers.tsx` and `FirstTracker.tsx`: the trackers there are to add,
//! each with its way in.

use std::time::Duration;

use rune::{El, Side, TextStyle, Tx, col, icon, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Entry, Item, Look, Menu, Size, Variant, menu_trigger, spinner};
use ui_base::{App, type_};
use ui_issues::{TrackerPlugin, tracker_icon, tracker_of_id};

use crate::market::{self, Listing, Market, Offer, install_count, plugin_maker};
use crate::rows::{CardRow, LIST_TRACKER_PROMPT, cancel_or_confirm, card, icon_tile};
use crate::{Done, State, connect, on_row, state};

/// Where a list of offers is drawn. The two are never on screen together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Settings,
    /// The Issues page before any tracker is on it.
    First,
}

impl Spot {
    pub fn row(self, id: &str) -> String {
        match self {
            Spot::Settings => format!("offer/{id}"),
            Spot::First => format!("first/{id}"),
        }
    }

    /// What follows a tracker connected from here.
    pub fn connected(self, app: &mut App, id: &str) {
        if self == Spot::First {
            ui_issues::set_issue_tracker(app, tracker_of_id(id));
        }
    }
}

#[derive(Default)]
pub struct List {
    /// Every plugin shows, not the first few.
    pub all: bool,
    /// The copied prompt's check mark, and which press it is for.
    pub copied: bool,
    copies: u32,
    shown: bool,
}

/// How many plugins show before Show more.
const FEW: usize = 3;
const COPIED: Duration = Duration::from_millis(1600);

/// A refusal in the tracker's own words.
pub fn error_line(look: &Look, words: String, font: TextStyle) -> El {
    text(words).font(font).color(look.c.destructive).wrap()
}

/// `FirstTracker.tsx`.
pub fn first(app: &App) -> El {
    let look = app.look();
    let heading = text("Pick your issue tracker")
        .font(TextStyle {
            line_height: 28.0,
            tracking: -0.18,
            ..TextStyle::new(18.0, 500.0)
        })
        .color(look.c.foreground)
        .role("heading");
    let column = col()
        .w_full()
        .max_w(448.0)
        .gap(20.0)
        .child(heading)
        .children(draw(app, Spot::First));
    // Centred while it fits, and scrolled from its top once it doesn't.
    let page = col()
        .w_full()
        .min_h_frac(1.0)
        .px(24.0)
        .py(24.0)
        .items_center()
        .justify_center()
        .child(column);
    col()
        .key("first-tracker")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(page)
}

/// The list and the prompt under it, for whoever spaces them.
pub fn draw(app: &App, spot: Spot) -> [El; 2] {
    let look = app.look();
    let trackers = ui_issues::data(app).trackers();
    let listings = app.part::<Market>().and_then(|m| m.listings.as_deref()).unwrap_or(&[]);
    let (mut shown, mut plugins) = market::offers(trackers.view(), listings);
    let list = app.part::<State>().map(|s| &s.lists[spot as usize]);
    let more = plugins.len().saturating_sub(FEW);
    let all = list.is_some_and(|l| l.all);
    if !all {
        plugins.truncate(FEW);
    }
    shown.extend(plugins);

    let mut offers = col()
        .key(format!("offers/{}", spot as usize))
        .w_full()
        .gap(8.0)
        .on_mount(move |app: &mut App, _: &mut Tx| {
            state(app).lists[spot as usize].shown = true;
            market::want(app, move |app| {
                app.part::<State>().is_some_and(|s| s.lists[spot as usize].shown)
            });
        })
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            // The Issues page is hidden rather than left, so [`tidy_first`] ends that one.
            if spot == Spot::Settings {
                forget(app, spot);
            }
        });
    if !shown.is_empty() {
        offers = offers.child(card(look, shown.iter().map(|offer| offer_row(app, spot, offer))));
    }
    if !all && more > 0 {
        offers = offers.child(
            quiet(format!("offers/{}/more", spot as usize), format!("Show {more} more"))
                .build(look)
                .ml(-10.0)
                .self_start()
                .on_press(move |app: &mut App| state(app).lists[spot as usize].all = true),
        );
    }
    let copied = list.is_some_and(|l| l.copied);
    [offers, make_your_own(look, spot, copied)]
}

/// Ends a list, with the dialog raised from it.
fn forget(app: &mut App, spot: Spot) {
    let state = state(app);
    state.lists[spot as usize] = List::default();
    if state.dialog.as_ref().is_some_and(|d| d.from == Some(spot)) {
        connect::drop_dialog(app);
    }
}

/// Ends the first screen's list once a tracker is on Issues, and until then
/// the rows it no longer offers.
pub fn tidy_first(app: &mut App) {
    let trackers = ui_issues::data(app).trackers();
    let over = !trackers.on_issues().is_empty();
    let (built_in, plugins) = market::offers(trackers.view(), &[]);
    let listings = app.part::<Market>().and_then(|m| m.listings.as_deref()).unwrap_or(&[]);
    let mut kept: Vec<String> = listings.iter().map(|l| Spot::First.row(&l.name)).collect();
    kept.extend(built_in.iter().chain(&plugins).map(|o| Spot::First.row(&o.id)));
    state(app)
        .rows
        .retain(|key, _| !key.starts_with("first/") || (!over && kept.contains(key)));
    if over {
        forget(app, Spot::First);
    }
}

fn quiet(key: String, label: impl Into<String>) -> Button {
    Button::new(key)
        .label(label)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .muted()
}

/// For a tracker nobody has made a plugin for: a prompt for the reader's own AI.
fn make_your_own(look: &Look, spot: Spot, copied: bool) -> El {
    let glyph = if copied { &lucide::CHECK } else { &lucide::COPY };
    quiet(
        format!("offers/{}/copy", spot as usize),
        "Copy prompt to build a tracker integration",
    )
    .trailing(
        icon(glyph, 14.0)
            .color(look.c.muted_foreground)
            .group_color(look.c.foreground),
    )
    .build(look)
    .ml(-10.0)
    .self_start()
    .on_press(move |_: &mut App, tx: &mut Tx| {
        tx.copy_then(LIST_TRACKER_PROMPT, move |app: &mut App, copied, _| match copied {
            Ok(()) => mark_copied(app, spot),
            Err(e) => log::warn!("could not copy: {e:?}"),
        });
    })
}

pub fn mark_copied(app: &mut App, spot: Spot) {
    let list = &mut state(app).lists[spot as usize];
    list.copied = true;
    list.copies += 1;
    let mine = list.copies;
    app.after(COPIED, move |app, _| {
        let list = &mut state(app).lists[spot as usize];
        if list.copies == mine {
            list.copied = false;
        }
    });
}

fn offer_row(app: &App, spot: Spot, offer: &Offer) -> El {
    let look = app.look();
    let key = spot.row(&offer.id);
    let held = app.part::<State>().map(|s| s.row(&key)).unwrap_or_default();
    let mut controls = Vec::new();
    if let Some(plugin) = &offer.plugin {
        controls.push(plugin_menu(app, &key, plugin, offer.listing.as_ref(), false));
    }
    let verb = if offer.signed_in.is_some() { "Use" } else { "Connect" };
    let waits = held.busy || offer.reading;
    let mut button = Button::new(format!("{key}/add"))
        .label(verb)
        .name(format!("{verb} {}", offer.name))
        .variant(Variant::Outline)
        .size(Size::Sm)
        .disabled(waits);
    if waits {
        button = button.leading(spinner(12.0, look.c.foreground));
    }
    let (id, signed_in, asked) = (key.clone(), offer.signed_in.is_some(), offer.clone());
    controls.push(button.build(look).on_press(move |app: &mut App, _: &mut Tx| {
        if signed_in {
            put_on(app, spot, &asked.id, id.clone());
        } else {
            connect::raise(app, asked.clone(), Some(spot));
        }
    }));
    let gone = key.clone();
    CardRow {
        icon: icon_tile(
            look,
            tracker_icon(
                app,
                tracker_of_id(&offer.id),
                listed_icon(offer),
                16.0,
                look.c.foreground,
            ),
        ),
        title: offer.name.clone(),
        detail: Some(detail(look, offer)),
        below: held.error.map(|e| error_line(look, e, type_::XS)),
        controls,
    }
    .build(look, &key)
    .on_unmount(move |app: &mut App, _: &mut Tx| {
        if spot == Spot::Settings {
            state(app).rows.remove(&gone);
        }
    })
}

pub fn listed_icon(offer: &Offer) -> Option<&str> {
    offer.listing.as_ref()?.icon.as_deref()
}

/// Puts one whose CLI is signed in already on the Issues page.
fn put_on(app: &mut App, spot: Spot, id: &str, key: String) {
    let row = state(app).rows.entry(key.clone()).or_default();
    (row.busy, row.error) = (true, None);
    let asked = id.to_string();
    ui_issues::set_tracker_on(app, tracker_of_id(id), true, move |app, refused, _| {
        let on = refused.is_none();
        on_row(app, &key, |r| {
            r.busy = false;
            r.error = refused;
        });
        if on {
            spot.connected(app, &asked);
        }
    });
}

/// Empty for a built-in one signed out, and still there: React's row keeps the
/// line's 2px gap, which sits its name a pixel up.
fn detail(look: &Look, offer: &Offer) -> El {
    let ink = look.c.muted_foreground;
    let line = |words: String| text(words).font(type_::XS).color(ink).wrap();
    let words = row().items_center().gap(12.0);
    if let Some(who) = &offer.signed_in {
        return words.child(line(format!("Signed in as {who}")));
    }
    let (plugin, listing) = (offer.plugin.as_ref(), offer.listing.as_ref());
    if plugin.is_none() && listing.is_none() {
        return words;
    }
    let by = match plugin_maker(plugin, listing) {
        Some(maker) => format!("Plugin by {}", maker.author),
        None => "Plugin".into(),
    };
    // A folder's copy isn't the one the listing counts.
    let counted = plugin.is_none_or(|p| p.listed.is_some());
    let count = listing.and_then(|l| l.installs).filter(|_| counted);
    words
        .child(line(by))
        .children(install_count(count).map(|shown| installs(look, count, shown)))
}

/// `InstallCount.tsx`: how often a plugin was installed, beside a download mark.
fn installs(look: &Look, count: Option<u64>, shown: String) -> El {
    let ink = look.c.muted_foreground;
    let of = if count == Some(1) { "install" } else { "installs" };
    row()
        .items_center()
        .gap(4.0)
        .label(format!("{} {of}", count.unwrap_or_default()))
        .child(icon(&dray::DOWNLOAD, 14.0).color(ink))
        .child(text(shown).font(type_::XS).color(ink))
}

fn menu_id(row: &str) -> String {
    format!("plugin/{row}")
}

/// Updates an installed plugin where its listing has moved on, or removes it.
/// `connected` lets go of its account first, a connected one being refused otherwise.
pub fn plugin_menu(app: &App, row_key: &str, plugin: &TrackerPlugin, listing: Option<&Listing>, connected: bool) -> El {
    let look = app.look();
    let held = app.part::<State>().map(|s| s.row(row_key)).unwrap_or_default();
    if held.plugin_busy {
        return spinner(16.0, look.c.foreground);
    }
    let key = menu_id(row_key);
    if held.plugin_asking {
        let (cancel, asked, id) = (row_key.to_string(), row_key.to_string(), plugin.id.clone());
        return cancel_or_confirm(
            look,
            &key,
            "Remove",
            false,
            move |app: &mut App, _: &mut Tx| on_row(app, &cancel, |r| r.plugin_asking = false),
            move |app: &mut App, _: &mut Tx| remove(app, &asked, &id, connected),
        );
    }
    let open = app.menu(&key);
    if let Some(open) = open {
        // One added from a folder or git names no commit, so no update is offered.
        let behind = listing.filter(|l| {
            plugin
                .listed
                .as_ref()
                .is_some_and(|at| !at.is_empty() && *at != l.commit)
        });
        let mut entries: Vec<Entry<App>> = Vec::new();
        if let Some(listing) = behind {
            let (row, listing) = (row_key.to_string(), listing.clone());
            let update =
                Item::new("Update plugin").on_select(move |app: &mut App, _: &mut Tx| update(app, &row, &listing));
            entries.push(update.into());
        }
        let row = row_key.to_string();
        let ask = Item::new("Remove plugin").on_select(move |app: &mut App, _: &mut Tx| {
            state(app).rows.entry(row.clone()).or_default().plugin_asking = true
        });
        entries.push(ask.into());
        let menu = Menu::new(open.id.clone(), open.at.clone(), entries)
            .width(176.0)
            .align_end();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let button = format!("{key}/more");
    let more = Button::new(button.clone())
        .name(format!("Update or remove the {} plugin", plugin.name))
        .icon(&lucide::ELLIPSIS)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .menu_open(open.is_some())
        .build(look);
    menu_trigger(more, move |app: &mut App, _| {
        app.open_menu(key.clone(), At::Key(button.clone(), Side::Bottom))
    })
}

/// Marks the row busy, and answers what to run once the job has landed.
fn started(app: &mut App, key: &str) -> Done {
    let row = state(app).rows.entry(key.into()).or_default();
    row.plugin_busy = true;
    row.error = None;
    let key = key.to_string();
    Box::new(move |app, why, _| {
        on_row(app, &key, |r| {
            r.plugin_busy = false;
            r.plugin_asking = false;
            if why.is_some() {
                r.error = why;
            }
        });
    })
}

fn update(app: &mut App, key: &str, listing: &Listing) {
    let done = started(app, key);
    market::install(app, listing, done);
}

fn remove(app: &mut App, key: &str, id: &str, connected: bool) {
    let done = started(app, key);
    if !connected {
        return market::remove(app, id, done);
    }
    let gone = id.to_string();
    ui_issues::disconnect(app, tracker_of_id(id), move |app, refused, tx| match refused {
        None => market::remove(app, &gone, done),
        refused => done(app, refused, tx),
    });
}
