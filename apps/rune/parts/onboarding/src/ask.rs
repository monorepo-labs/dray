//! What onboarding's last page asked for, carried out once there is a Dray Bot
//! to open: its chat, on the agent picked, and the first task sent there
//! (`takeDrayBotAsk` in `App.tsx`).

use rune::Tx;
use ui_base::onboarding::{DrayBotAsk, dray_bot_asked, take_dray_bot_ask};
use ui_base::{Action, App};

/// The ask being carried out, until the bot's chat is on screen.
#[derive(Default)]
struct Carrying(Option<DrayBotAsk>);

/// Onboarding introduces Dray Bot and ends in its chat.
fn dray_bot(app: &App) -> Option<String> {
    let bots = &app.store.bots;
    let bot = bots
        .iter()
        .find(|b| b.welcome.as_ref().is_some_and(|w| !w.is_empty()))
        .or(bots.first())?;
    Some(bot.id.clone())
}

fn on_screen(app: &App, id: &str) -> bool {
    let Some(open) = app.store.selected() else {
        return app.welcome_bot().is_some_and(|b| b.id == id);
    };
    let bot = app.store.bots.iter().find(|b| b.id == id);
    bot.and_then(|b| app.store.bot_session(b))
        .is_some_and(|chat| chat.session_id == open)
}

/// Does what can be done of it now. Answers whether anything was.
pub fn carry(app: &mut App, tx: &mut Tx) -> bool {
    let asked = dray_bot_asked(app);
    if !asked && app.part::<Carrying>().is_none_or(|c| c.0.is_none()) {
        return false;
    }
    let Some(bot) = dray_bot(app) else { return false };
    if asked {
        let ask = take_dray_bot_ask(app);
        app.part_mut::<Carrying>().0 = ask;
        app.nav.settings = None;
        if !on_screen(app, &bot) {
            app.act(Action::OpenBot(bot.clone()), tx);
        }
    }
    if !on_screen(app, &bot) {
        return asked;
    }
    let Some(ask) = app.part_mut::<Carrying>().0.take() else {
        return asked;
    };
    if let Some((harness, model)) = ask.agent {
        app.chats(|store| {
            if store.controls.harness != harness {
                store.set_harness(harness);
            }
            if !model.is_unset() && store.controls.model != model {
                store.set_model(model, None);
            }
        });
        app.act(Action::Picked, tx);
    }
    match (ask.prompt, app.store.selected()) {
        (Some(text), Some(_)) => app.act(Action::SendPrompt(text), tx),
        // A bot nobody has written to has no chat to send to yet: its page starts one.
        (Some(text), None) => {
            let compose = Action::Compose {
                session: None,
                caret: text.len(),
                text,
            };
            app.act(compose, tx);
            app.act(Action::Submit, tx);
        }
        (None, _) => {}
    }
    app.act(Action::FocusComposer, tx);
    true
}
