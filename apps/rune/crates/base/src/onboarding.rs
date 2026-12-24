//! Which of onboarding's pages this launch owes, and what its last page asks
//! for (`components/onboarding/state.ts`). `onboarding` draws the first half,
//! ahead of the sign-in gate; `first-run` the second, past it.

use dray_core::harness::Harness;
use dray_core::models::ModelId;

use crate::App;
use crate::sign_in::{ONBOARDED, SIGNED_IN};

/// Set from setup's end until the bot's pages are done. They come after the
/// sign-in gate, so a quit at the gate, or a restart there, reopens on them.
pub const BOT_STEPS: &str = "dray.onboardingBot";

/// What the last page hands the app: the agent the bot runs on, and the first
/// task to send it, where one was picked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrayBotAsk {
    pub prompt: Option<String>,
    pub agent: Option<(Harness, ModelId)>,
}

#[derive(Default)]
struct Owed {
    setup: bool,
    bot: bool,
    this_run: bool,
    ask: Option<DrayBotAsk>,
}

/// Works out what is owed, once, at launch. Welcome and setup are shown once,
/// only where the sign-in gate stands, and never to a reader this app has seen
/// signed in, who used Dray before onboarding existed.
pub fn launch(app: &mut App, gated: bool) {
    let is_set = |key| app.prefs.str(key) == Some("1");
    let setup = gated && !is_set(ONBOARDED) && !is_set(SIGNED_IN);
    let bot = is_set(BOT_STEPS);
    *app.part_mut::<Owed>() = Owed {
        setup,
        bot,
        this_run: setup || bot,
        ask: None,
    };
}

/// Whether welcome and setup are on screen.
pub fn setup_due(app: &App) -> bool {
    app.part::<Owed>().is_some_and(|o| o.setup)
}

/// Whether the bot's pages are owed: drawn once the app is past the gate.
pub fn bot_due(app: &App) -> bool {
    app.part::<Owed>().is_some_and(|o| o.bot)
}

/// Whether either half of onboarding shows this run. It stays true once done.
pub fn this_run(app: &App) -> bool {
    app.part::<Owed>().is_some_and(|o| o.this_run)
}

/// Setup is done, here for good: the sign-in gate is next, or the app for a
/// reader already signed in, with the bot's pages over it.
pub fn finish_setup(app: &mut App) {
    app.prefs.set(ONBOARDED, "1");
    app.prefs.set(BOT_STEPS, "1");
    let owed = app.part_mut::<Owed>();
    owed.setup = false;
    owed.bot = true;
}

/// The bot's pages are done; Dray Bot's chat is next.
pub fn finish(app: &mut App) {
    app.prefs.set(BOT_STEPS, serde_json::Value::Null);
    app.part_mut::<Owed>().bot = false;
}

/// Asks the app to open Dray Bot's chat once it can, on `ask.agent`, and send
/// `ask.prompt` there. The ask waits for there to be a Dray Bot to open.
pub fn ask_to_open_dray_bot(app: &mut App, ask: DrayBotAsk) {
    app.part_mut::<Owed>().ask = Some(ask);
}

/// Whether Dray Bot's chat is waiting to be opened.
pub fn dray_bot_asked(app: &App) -> bool {
    app.part::<Owed>().is_some_and(|o| o.ask.is_some())
}

/// Clears the ask, answering what came with it.
pub fn take_dray_bot_ask(app: &mut App) -> Option<DrayBotAsk> {
    app.part_mut::<Owed>().ask.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launched(prefs: &[(&str, &str)], gated: bool) -> App {
        let mut app = App::bare();
        for (key, value) in prefs {
            app.prefs.set(key, *value);
        }
        launch(&mut app, gated);
        app
    }

    #[test]
    fn a_first_launch_owes_setup_only_where_the_gate_stands() {
        assert!(setup_due(&launched(&[], true)));
        assert!(!setup_due(&launched(&[], false)));
        assert!(!setup_due(&launched(&[(ONBOARDED, "1")], true)));
        assert!(!setup_due(&launched(&[(SIGNED_IN, "1")], true)));
    }

    #[test]
    fn the_bots_pages_follow_setup_and_survive_a_restart() {
        let mut app = launched(&[], true);
        assert!(this_run(&app) && !bot_due(&app));
        finish_setup(&mut app);
        assert!(!setup_due(&app) && bot_due(&app));

        launch(&mut app, true);
        assert!(!setup_due(&app) && bot_due(&app) && this_run(&app));
        finish(&mut app);
        assert!(!bot_due(&app) && this_run(&app));

        launch(&mut app, true);
        assert!(!this_run(&app));
    }

    #[test]
    fn an_ask_is_taken_once() {
        let mut app = launched(&[], true);
        assert!(!dray_bot_asked(&app));
        let ask = DrayBotAsk {
            prompt: Some("Fix it".into()),
            agent: None,
        };
        ask_to_open_dray_bot(&mut app, ask.clone());
        assert!(dray_bot_asked(&app));
        assert_eq!(take_dray_bot_ask(&mut app), Some(ask));
        assert_eq!(take_dray_bot_ask(&mut app), None);
    }
}
