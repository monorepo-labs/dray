//! Puts the part into a moment a snapshot can't press its way to: an answer
//! still out, a refusal, a field half filled.

use rune::{TextEdit, Tx};
use ui_base::{App, Value};

use crate::connect::{self, Connect, Step};
use crate::data::{Trackers, View};
use crate::market::{Market, Offer, offers};
use crate::offers::{Spot, mark_copied};
use crate::{Row, data, market, state};

/// The server's answer to `get_integrations`, as just read.
pub fn signed_in(app: &mut App, view: Value) {
    let view: View = serde_json::from_value(view).expect("a fixture is an IntegrationsView");
    app.part_mut::<Trackers>().view = Some(view);
    market::want(app, |_| true);
    crate::mark::load(app);
}

/// Changes nothing but the pick, as the menu does.
pub fn pick(app: &mut App, id: &str) {
    data::pick(app, id, &mut Tx::default());
}

pub fn refused(app: &mut App, id: &str) {
    app.part_mut::<Trackers>().refused.insert(id.into());
}

fn row<'a>(app: &'a mut App, key: &str) -> &'a mut Row {
    state(app).rows.entry(key.into()).or_default()
}

/// `on/<id>`, `offer/<id>` or `first/<id>`, asking to be sure.
pub fn asking(app: &mut App, key: &str) {
    row(app, key).asking = true;
}

pub fn asking_plugin(app: &mut App, key: &str) {
    row(app, key).plugin_asking = true;
}

pub fn busy(app: &mut App, key: &str) {
    row(app, key).busy = true;
}

pub fn busy_plugin(app: &mut App, key: &str) {
    row(app, key).plugin_busy = true;
}

pub fn failed(app: &mut App, key: &str, why: &str) {
    row(app, key).error = Some(why.into());
}

/// The first screen after Show more and a copied prompt.
pub fn opened(app: &mut App) {
    state(app).lists[Spot::First as usize].all = true;
    mark_copied(app, Spot::First);
}

fn offer(app: &App, id: &str) -> Offer {
    let view = app.part::<Trackers>().and_then(|t| t.view.as_ref());
    let listings = app.part::<Market>().and_then(|m| m.listings.as_deref());
    let (mut all, plugins) = offers(view, listings.unwrap_or(&[]));
    all.extend(plugins);
    all.into_iter().find(|o| o.id == id).expect("an offer with that id")
}

/// The dialog, raised from Settings.
pub fn connect(app: &mut App, id: &str) {
    let offer = offer(app, id);
    connect::raise(app, offer, Some(Spot::Settings));
}

pub fn typed(app: &mut App, field: &str, words: &str) {
    let mut edit = TextEdit::default();
    edit.text = words.into();
    state(app).given.insert(field.into(), edit);
}

fn dialog(app: &mut App) -> &mut Connect {
    state(app).dialog.as_mut().expect("the dialog is up")
}

pub fn refuse_form(app: &mut App, why: &str) {
    dialog(app).error = Some((Step::Form, why.into()));
}

pub fn refuse_cli(app: &mut App, why: &str) {
    dialog(app).error = Some((Step::Cli, why.into()));
}

pub fn refuse_add(app: &mut App, why: &str) {
    dialog(app).error = Some((Step::Add, why.into()));
}

pub fn adding(app: &mut App) {
    dialog(app).adding = true;
}

pub fn checking(app: &mut App) {
    app.part_mut::<Trackers>().busy = true;
}
