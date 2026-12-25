//! A bot's chat before it has a session (`BotWelcome.tsx`): its greeting, as
//! its first replies in the column a transcript takes. The first send starts the
//! session and writes the same messages into its log, so nothing moves when the
//! real chat takes this one's place.

use rune::{El, ScrollSpec, Transition, Tx, col, row};
use ui_base::App;
use ui_base::dray_core::bots::Bot;
use ui_base::shell::COLUMN;

use crate::State;
use crate::bubble::{WIDEST, bubble};

/// What `bot` opens on: its greeting, or its one welcome from before those.
pub fn welcome(app: &App, bot: &Bot) -> El {
    let one = bot.welcome.as_slice();
    let said = if bot.greeting.is_empty() {
        one
    } else {
        &bot.greeting[..]
    };
    let laid = ui_base::laid_width(&format!("welcome-{}", bot.id));
    let pane = laid.unwrap_or_else(|| app.part::<State>().map_or(0.0, |s| s.welcome));
    let pane = if pane > 0.0 { pane.min(COLUMN) } else { COLUMN };
    let widest = (pane - 48.0) * WIDEST;
    let bubbles = said.iter().enumerate().map(|(i, said)| {
        let key = format!("welcome-{}-{i}", bot.id);
        bubble(app, None, (&key, &key), said, widest, false).key(key)
    });
    let column = col()
        .w_full()
        .max_w(COLUMN)
        .padding(24.0)
        .gap(16.0)
        .items_start()
        .selection_group(true)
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
        .on_layout_tx(|app: &mut App, [_, _, w, _], tx: &mut Tx| {
            let held = &mut app.part_mut::<State>().welcome;
            if *held == w {
                tx.live_only();
            }
            *held = w;
        })
        .child(column);
    app.look().scroll_bar().fill_viewport(scroller)
}
