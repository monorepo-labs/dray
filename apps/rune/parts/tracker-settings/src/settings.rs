//! `TrackerSettings.tsx`, Settings › Integrations: what is listed first is what
//! the Issues page offers.

use rune::{El, Tx, col, text};
use ui_base::kit::{Button, Size, Variant};
use ui_base::{App, type_};

use crate::data::{self, OnIssues, Trackers, account_line};
use crate::offers::{self, Spot, error_line};
use crate::rows::{CardRow, cancel_or_confirm, card, icon_tile, section};
use crate::{Row, State, mark, market, on_row, state};

pub fn draw(app: &App) -> El {
    let look = app.look();
    let page = col().w_full().gap(16.0);
    let Some(trackers) = app.part::<Trackers>().filter(|t| t.view.is_some()) else {
        return page;
    };
    let on = trackers.on_issues();
    let mut page = page;
    if !on.is_empty() {
        let rows = on.iter().map(|row| on_row_el(app, trackers, row));
        page = page.child(section(look, "On the Issues page", [card(look, rows)]));
    }
    page.child(section(look, "Add a tracker", offers::draw(app, Spot::Settings)))
}

fn on_row_el(app: &App, trackers: &Trackers, row: &OnIssues) -> El {
    let look = app.look();
    let id = row.id.clone();
    let key = format!("on/{id}");
    let held = app.part::<State>().map(|s| s.row(&key)).unwrap_or_default();
    let line = |words: String, ink| text(words).font(type_::XS).color(ink).wrap();
    let detail = match &row.account {
        Some(account) => Some(line(account_line(account), look.c.muted_foreground)),
        None if row.reading => None,
        None => Some(line("Signed out".into(), look.c.destructive)),
    };
    let controls = if held.asking {
        let (cancel, asked, confirm) = (key.clone(), key.clone(), id.clone());
        vec![cancel_or_confirm(
            look,
            &key,
            "Disconnect",
            trackers.busy,
            move |app: &mut App, _: &mut Tx| on_row(app, &cancel, |r| r.asking = false),
            move |app: &mut App, _: &mut Tx| {
                let key = asked.clone();
                data::disconnect(
                    app,
                    &confirm,
                    Box::new(move |app, refused, _| {
                        on_row(app, &key, |r| {
                            r.error = refused;
                            r.asking = false;
                        });
                    }),
                );
            },
        )]
    } else {
        let ask = key.clone();
        let mut controls = Vec::new();
        if let Some(plugin) = trackers.plugin(&id) {
            controls.push(offers::plugin_menu(app, &key, plugin, market::listing(app, &id), true));
        }
        controls.push(
            Button::new(format!("{key}/disconnect"))
                .label("Disconnect")
                .variant(Variant::Outline)
                .size(Size::Sm)
                .build(look)
                .on_press(move |app: &mut App| {
                    // The plugin's menu goes meanwhile, and what it was asking with it.
                    let row = state(app).rows.entry(ask.clone()).or_default();
                    *row = Row {
                        asking: true,
                        error: row.error.take(),
                        ..Row::default()
                    };
                }),
        );
        controls
    };
    let gone = key.clone();
    CardRow {
        icon: icon_tile(look, mark::mark(app, &id, None, |e| e.color(look.c.foreground))),
        title: trackers.name(&id),
        detail,
        below: held.error.map(|e| error_line(look, e, type_::XS)),
        controls,
    }
    .build(look, &key)
    .on_unmount(move |app: &mut App, _: &mut Tx| drop(state(app).rows.remove(&gone)))
}
