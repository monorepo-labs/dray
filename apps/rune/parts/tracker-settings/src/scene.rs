//! Puts the part into a moment a snapshot can't press its way to: an answer
//! still out, a refusal, a field half filled.

use dray_core::issues::IssueTracker;
use rune::TextEdit;
use ui_base::App;

use crate::connect::{self, Connect, Step};
use crate::market::{Market, Offer, offers};
use crate::offers::{Spot, mark_copied};
use crate::{Row, market, state};

/// What the server answers of its trackers and of the marketplace, as just read.
pub fn read(app: &mut App) {
    ui_issues::read_trackers(app);
    market::want(app, |_| true);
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
    let view = ui_issues::data(app).trackers().view();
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

/// For a server that never answers `connect_linear`.
pub fn checking(app: &mut App) {
    ui_issues::connect(app, IssueTracker::Linear, Default::default(), |_, _, _| {});
}
