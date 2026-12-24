//! A bot's chat before it has a session (`BotWelcome.tsx`): its greeting, as
//! its first replies in the column a transcript takes. The first send starts the
//! session and writes the same messages into its log, so nothing moves when the
//! real chat takes this one's place.

use rune::{El, ScrollSpec, Transition, col, row};
use ui_base::App;
use ui_base::dray_core::bots::Bot;
use ui_base::shell::COLUMN;

use crate::bubble::{WIDEST, bubble};

/// What `bot` opens on: its greeting, or its one welcome from before those.
pub fn welcome(app: &App, bot: &Bot) -> El {
    let one = bot.welcome.as_slice();
    let said = if bot.greeting.is_empty() {
        one
    } else {
        &bot.greeting[..]
    };
    let widest = (COLUMN - 48.0) * WIDEST;
    let bubbles = said.iter().enumerate().map(|(i, said)| {
        let key = format!("welcome-{}-{i}", bot.id);
        bubble(app, None, &key, said, widest, false).key(key)
    });
    let column = col()
        .w_full()
        .max_w(COLUMN)
        .padding(24.0)
        .gap(16.0)
        .items_start()
        .children(bubbles);
    let scroller = row()
        .key(format!("welcome-{}", bot.id))
        .scroll(ScrollSpec::default())
        .w_full()
        .h_full()
        .min_h(0.0)
        .justify_center()
        .items_start()
        .transition(Transition::none())
        .child(column);
    app.look().scroll_bar().fill_viewport(scroller)
}
