//! Onboarding's first half, welcome and setup (#1421): the page a new reader
//! meets before signing in, drawn like the gate, black, since it is the brand's
//! own page rather than the app's. It ends at the gate. The second half is
//! `first-run`'s, past it; [`ui_base::onboarding`] holds what the two share.

mod agents;
mod ask;
mod flow;
mod github;
mod method;
mod music;
mod mute;
mod run;
mod setup;
mod shimmer;
#[cfg(test)]
mod tests;
mod track;
mod welcome;

use rune::{El, KeyEvent, Tx};
use ui_base::sign_in::gates_sign_in;
use ui_base::{App, Cover, Part, Place, Value, Work, onboarding};
use ui_signin::method::choices;

pub use agents::Os;
pub use flow::{Step, hold};

/// The part's own id, and the name its reading of the accounts goes by.
const ID: &str = "onboarding";

pub struct Onboarding;

/// Works out what this launch owes, and starts on it where that is the first half.
pub fn launch(app: &mut App, gated: bool) {
    onboarding::launch(app, gated);
    if onboarding::setup_due(app) {
        flow::start(app);
    }
}

/// Puts the song as `playing` and `muted` say, having played: what a snapshot draws.
pub fn song(app: &mut App, playing: bool, muted: bool) {
    let music = app.part_mut::<music::Music>();
    music.played = true;
    music.playing = playing;
    music.muted = muted;
}

/// Presses a card: an agent's wire name, or `gh`.
pub fn press(app: &mut App, card: &str, tx: &mut Tx) {
    match agents::rows(app).iter().find(|r| r.harness.wire_name() == card) {
        Some(row) => agents::act(app, row.harness, tx),
        None => github::act(app, tx),
    }
}

/// Picks the API key way in, in the open choice, with `key` typed.
pub fn pick_key(app: &mut App, key: &str) {
    let choices = choices(app, agents::choosing(app));
    let pick = &mut app.part_mut::<agents::Agents>().pick;
    pick.method = choices.options.into_iter().find(|o| o.needs_key);
    pick.key = rune::TextEdit::new(key);
}

/// Saves what [`pick_key`] typed.
pub fn save(app: &mut App) {
    agents::save_key(app);
}

fn open_page(url: &str, tx: &mut Tx) {
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open {url}: {e:?}");
    }
}

impl Part for Onboarding {
    fn id(&self) -> &'static str {
        ID
    }

    fn init(&self, app: &mut App) {
        launch(app, gates_sign_in());
    }

    fn cover(&self, app: &App) -> Option<Cover> {
        onboarding::setup_due(app).then_some(Cover::Over)
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Cover => flow::page(app),
            Place::MuteButton => mute::button(app),
            _ => None,
        }
    }

    /// Only the page on top hears a key first, so the vault's own turn never comes.
    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        onboarding::setup_due(app) && ui_vault::ends_with_field(app, key, tx)
    }

    fn frame(&self, clock: f64, app: &mut App, tx: &mut Tx) -> bool {
        flow::frame(clock, app, tx) | ask::carry(app, tx)
    }

    fn focus(&self, focused: bool, app: &mut App, _: &mut Tx) {
        if focused {
            flow::focused(app);
        }
    }

    fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
        run::answer(cmd, args, app)
    }
}
