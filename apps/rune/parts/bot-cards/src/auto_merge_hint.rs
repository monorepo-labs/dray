//! Under a merge card in a bot's chat, outside it: the bot's Auto merge switch
//! and what it is for, until the reader turns it on once or asks for it to go
//! (`components/chat/AutoMergeHint.tsx`).

use rune::{El, Tx, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::kit::{self, Button, Size, Variant};
use ui_base::store::{Read, server_of_path};
use ui_base::{App, error_text, json, type_};

use crate::merge_card::{WIDTH, offered};
use crate::{Shown, State, state, visit};

/// Gone for good on this device. Settings → Agents is where it changes after.
const HIDDEN: &str = "dray.autoMergeHintHidden";

/// One card's strip, from when it is first drawn: the card Auto merge was
/// turned on under keeps it, to show it took, and later ones don't.
#[derive(Default)]
pub struct Hint {
    hidden: bool,
    here: bool,
    error: Option<String>,
}

impl Hint {
    /// On the card the switch was used under.
    pub fn here(error: Option<String>) -> Hint {
        Hint {
            hidden: false,
            here: true,
            error,
        }
    }
}

fn hidden(app: &App) -> bool {
    app.prefs.bool(HIDDEN).unwrap_or(false)
}

fn hide(app: &mut App) {
    if !hidden(app) {
        app.prefs.set(HIDDEN, true);
    }
}

/// Auto merge on for the bot of a card that would offer it, wherever that was
/// done, is the reader knowing about it.
pub fn notice_on(app: &mut App) {
    let mut shown = state(app).shown.values();
    let knows = |s: &Shown| offered(app, &s.session, &s.card).is_some_and(|bot| bot.auto_merge == Some(true));
    if !hidden(app) && shown.any(knows) {
        hide(app);
    }
}

pub fn draw(app: &App, card: &str, bot: &Bot) -> Option<El> {
    // Absent where the bot's agent takes no such permission.
    let on = bot.auto_merge?;
    let fresh = Hint {
        hidden: hidden(app),
        ..Hint::default()
    };
    let hint = state(app).hints.get(&visit(app, card)).unwrap_or(&fresh);
    if hint.hidden || (on && !hint.here) {
        return None;
    }
    let look = app.look();
    let c = &look.c;
    let said = match (&hint.error, on) {
        (Some(_), _) => "Couldn't change Auto merge",
        (None, true) => "Next time, 👍 finished work and your bot takes it from there",
        (None, false) => "Let your bot merge work you've approved",
    };
    let ink = if hint.error.is_some() {
        c.destructive
    } else {
        c.muted_foreground
    };
    let flip = |e: El| {
        let (card, bot, server) = (card.to_string(), bot.id.clone(), server_of_path(&bot.path).to_string());
        e.on_press(move |app: &mut App| toggle(app, &card, &bot, &server, !on))
    };
    let switch = kit::switch(look, &format!("auto-merge/{card}"), said, on);
    let label = text(said)
        .key(format!("auto-merge/{card}/label"))
        .font(type_::UI)
        .color(ink)
        .truncate()
        .grow(1.0)
        .min_w(0.0)
        .cursor(rune::Cursor::Pointer)
        .tab_index(-1);
    let label = match &hint.error {
        Some(why) => label.help(why.clone()),
        None => label,
    };
    let dismiss = (!hint.here).then(|| {
        let of = card.to_string();
        Button::new(format!("auto-merge/{card}/hide"))
            .label("Don't show again")
            .variant(Variant::Ghost)
            .size(Size::Xs)
            .muted()
            .build(look)
            .on_press(move |app: &mut App| {
                hide(app);
                let of = visit(app, &of);
                app.part_mut::<State>().hints.entry(of).or_default().hidden = true;
            })
    });
    let mounted = card.to_string();
    Some(
        row()
            .key(format!("auto-merge/{card}/strip"))
            .w_full()
            .max_w(WIDTH)
            .px(4.0)
            .gap(8.0)
            .items_center()
            .child(flip(switch))
            .child(flip(label))
            .children(dismiss)
            .on_mount(move |app: &mut App, _: &mut Tx| {
                let (hidden, of) = (hidden(app), visit(app, &mounted));
                let hints = &mut app.part_mut::<State>().hints;
                hints.entry(of).or_insert(Hint {
                    hidden,
                    ..Hint::default()
                });
            })
            .on_unmount(|app: &mut App, _: &mut Tx| notice_on(app)),
    )
}

fn toggle(app: &mut App, card: &str, bot: &str, server: &str, on: bool) {
    if on {
        hide(app);
    }
    let card = visit(app, card);
    let hint = app.part_mut::<State>().hints.entry(card.clone()).or_default();
    hint.error = None;
    hint.here |= on;
    let of = server.to_string();
    app.call_to(
        Some(server),
        "set_bot_auto_merge",
        json!({ "id": bot, "on": on }),
        move |app, reply, _| match reply {
            Ok(_) => app.read_from(&of, Read::Bots),
            Err(e) => {
                if let Some(hint) = app.part_mut::<State>().hints.get_mut(&card) {
                    hint.error = Some(error_text(&e));
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use ui_base::Value;

    use super::*;

    fn app(auto_merge: Value) -> App {
        let mut app = App::with_parts(&[&crate::BotCards]);
        let mut bot = json!({ "id": "bot", "name": "Dev", "path": "/bots/dev", "created": "2026-01-01T00:00:00Z" });
        if !auto_merge.is_null() {
            bot["autoMerge"] = auto_merge;
        }
        app.store.land_bots(json!([bot]));
        app.answers(&[("set_bot_auto_merge", Value::Null), ("list_bots", json!([bot]))]);
        app
    }

    fn drawn(app: &App, card: &str) -> bool {
        draw(app, card, &app.store.bots[0]).is_some()
    }

    #[test]
    fn offered_only_where_the_bot_takes_it_and_it_is_off() {
        assert!(drawn(&app(json!(false)), "e0"));
        assert!(!drawn(&app(json!(true)), "e0"));
        assert!(!drawn(&app(Value::Null), "e0"));
    }

    #[test]
    fn the_card_it_was_turned_on_under_keeps_it_and_later_ones_do_not() {
        let mut app = app(json!(false));
        toggle(&mut app, "e0", "bot", "local", true);
        app.store.bots[0].auto_merge = Some(true);
        assert!(drawn(&app, "e0"));
        assert!(!drawn(&app, "e1"));
        // Off again: this one still offers it, a new one stays out of the way.
        app.store.bots[0].auto_merge = Some(false);
        assert!(drawn(&app, "e0"));
        assert!(!drawn(&app, "e1"));
    }

    #[test]
    fn a_refusal_stays_on_its_card() {
        let mut app = app(json!(false));
        app.answers(&[]);
        toggle(&mut app, "e0", "bot", "local", true);
        assert!(state(&app).hints[&visit(&app, "e0")].error.is_some());
        toggle(&mut app, "e0", "bot", "local", false);
        assert!(state(&app).hints[&visit(&app, "e0")].error.is_some());
        app.answers(&[("set_bot_auto_merge", Value::Null)]);
        toggle(&mut app, "e0", "bot", "local", false);
        assert!(state(&app).hints[&visit(&app, "e0")].error.is_none());
    }
}
