//! The chords that step a pick without opening its menu.

use rune::{KeyEvent, Tx};
use ui_base::agents::picker_agents;
use ui_base::dray_core::models::{Effort, Model};
use ui_base::store::{Control, offers_fast};
use ui_base::{Action, App, Page, Shortcut, Start, pressed, shortlist};

use crate::binding::{Binding, For};
use crate::updates;

/// The model's chord. A menu open over the composer has it first, and a
/// terminal's program keeps its own.
pub fn model(key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
    let shell = tx.focused().is_some_and(|f| f.starts_with("terminal/"));
    if shell || app.nav.page == Page::Feed || !pressed(app, Shortcut::ModelNext, key, tx) {
        return false;
    }
    let session = match app.nav.page.is_new() {
        true => app.part::<Start>().and_then(Start::composer_key),
        false => app.nav.session.clone(),
    };
    app.typing_key(session.as_deref(), key, tx) || next_model(app, &For::Composer, tx)
}

pub fn key(key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
    let is = |app: &App, shortcut, tx: &Tx| pressed(app, shortcut, key, tx);
    let of = For::Composer;
    let page = matches!(app.nav.page, Page::Issues | Page::Pulls | Page::Feed | Page::Settings);
    if is(app, Shortcut::HarnessNext, tx) {
        let bound = Binding::of(app, &of);
        if page || (!bound.is_new && bound.busy) {
            return false;
        }
        let agents = picker_agents(app, &bound.server);
        let at = agents.iter().position(|a| *a == bound.harness);
        let (from, now) = (at.map_or(0, |at| at + 1), bound.harness);
        let mut ahead = (0..agents.len()).map(|i| agents[(from + i) % agents.len()]);
        let next = ahead.find(|&harness| {
            let step = Action::PickAgent { harness, step: true };
            !app.offer(&step, tx)
        });
        if let Some(next) = next.filter(|next| *next != now || agents.len() == 1) {
            of.set_harness(app, next, tx);
        }
        return true;
    }
    if is(app, Shortcut::EffortNext, tx) {
        let bound = Binding::of(app, &of);
        if bound.locked(Control::Effort) {
            return false;
        }
        if let Some(next) = next_effort(bound.picked(), bound.effort) {
            let model = bound.model.clone();
            of.set_model(app, model, Some(next), tx);
        }
        return true;
    }
    // The issues page's search has the same chord, while that page is up.
    if !page && is(app, Shortcut::ComposerFast, tx) {
        let bound = Binding::of(app, &of);
        if bound.locked(Control::Fast) || !offers_fast(bound.harness, bound.picked()) {
            return false;
        }
        let fast = bound.fast;
        of.set_fast(app, !fast, tx);
        return true;
    }
    is(app, Shortcut::AgentUpdate, tx) && updates::pressed(app)
}

/// Steps through the picker's own rows, so it never lands on a model the menu
/// doesn't draw.
fn next_model(app: &mut App, of: &For, tx: &mut Tx) -> bool {
    let bound = Binding::of(app, of);
    if bound.locked(Control::Model) {
        return false;
    }
    let stars = shortlist::stars(app, bound.harness);
    let rows = shortlist::shortlist(bound.models, &stars, &bound.model);
    if rows.len() > 1 {
        let at = rows.iter().position(|m| m.id == bound.model);
        let (from, now) = (at.map_or(0, |at| at + 1), bound.model.clone());
        let ahead: Vec<_> = (0..rows.len())
            .map(|i| rows[(from + i) % rows.len()].id.clone())
            .collect();
        let next = ahead.into_iter().find(|model| {
            let step = Action::PickModel {
                model: model.clone(),
                effort: None,
                step: true,
            };
            *model == now || !app.offer(&step, tx)
        });
        if let Some(next) = next.filter(|next| *next != now) {
            of.set_model(app, next, None, tx);
        }
    }
    true
}

/// The next level up, wrapping. Low is left out, and stays in the menu: a blind
/// chord landing on it makes the model worse at the work.
fn next_effort(model: Option<&Model>, now: Option<Effort>) -> Option<Effort> {
    let model = model?;
    let cycle: Vec<_> = model.efforts.iter().copied().filter(|e| *e != Effort::Low).collect();
    let from = now.or(model.default_effort);
    let at = cycle.iter().position(|e| Some(*e) == from);
    let next = at.map_or(0, |at| (at + 1) % cycle.len());
    cycle.get(next).copied()
}
