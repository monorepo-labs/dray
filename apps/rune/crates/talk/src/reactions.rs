//! Emoji on a message, the bot's and the reader's (`Reactions.tsx`,
//! `lib/reactions.ts`).

use std::collections::HashMap;
use std::rc::Rc;

use rune::{Align, Color, El, Side, TextStyle, Transition, Tx, icon, row, text};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::icons::lucide;
use ui_base::kit::{self, At, Entry, Item, Look, Menu};
use ui_base::theme::{Palette, mix};
use ui_base::turns::Event;
use ui_base::{App, radius};

use crate::ink::nudge;

/// The reactions there are, the bot's and the reader's alike, and what each
/// says: `EMOJI` in react.rs, which refuses any other.
pub const REACTIONS: [(&str, &str); 8] = [
    ("👍", "Like"),
    ("👎", "Dislike"),
    ("❤️", "Love"),
    ("😂", "Laughing"),
    ("🎉", "Celebrating"),
    ("✅", "Done"),
    ("👀", "Seen"),
    ("😢", "Sad"),
];

fn label(emoji: &str) -> &str {
    let known = REACTIONS.iter().find(|(e, _)| *e == emoji);
    known.map_or(emoji, |(_, label)| label)
}

/// The reader's newest reaction on each message, by event id. A bot's are the
/// other way round, and drawn by its chat's own rows.
pub fn reader_reactions(events: &[Event]) -> HashMap<String, String> {
    let mine = events.iter().filter_map(|e| match &e.payload {
        P::Reaction {
            message_id,
            emoji,
            by_user: true,
        } => Some((message_id.clone(), emoji.clone())),
        _ => None,
    });
    mine.collect()
}

/// `--reaction`: the chat pane's own colour, opaque.
fn pane(look: &Look) -> Color {
    let c = &look.c;
    match (look.palette == Palette::Default, look.dark) {
        (true, false) => look.var("--surface-sheet"),
        (true, true) => mix(c.background, 0.94, Color::WHITE),
        _ => c.background,
    }
}

/// How big a [`reaction_badge`] is.
pub const BADGE: f32 = 32.0;

/// A reaction as iMessage draws a tapback: a round chip in the chat pane's own
/// colour, edged by a hairline and ringed in that colour again, so it reads as
/// cut out of the bubble under it.
pub fn reaction_badge(app: &App, emoji: &str, mine: bool) -> El {
    const GLYPH: TextStyle = TextStyle::new(12.0, 400.0).lh(12.0);
    let look = app.look();
    let fill = pane(look);
    let (x, y) = nudge(emoji, GLYPH).unwrap_or_default();
    let who = if mine { "You" } else { "Bot" };
    let still = app.window.get().reduced_motion;
    let badge = row()
        .key("badge")
        .role("img")
        .label(format!("{who} reacted: {}", label(emoji)))
        .size(BADGE, BADGE)
        .center()
        .radius(BADGE / 2.0)
        .border(1.0, look.c.border)
        .fill(fill)
        .outline(3.0, 0.0, fill)
        .child(text(emoji.to_string()).font(GLYPH).offset(x, y).a11y_hidden());
    if still {
        return badge.transition(Transition::none());
    }
    kit::animate_in(badge, Transition::scale(0.5))
        .transition_motion(rune::Curve::tween(0.2, rune::Easing::EASE), rune::Anim::INSTANT)
}

/// What a reaction is made with. It gets the emoji.
pub type React = Rc<dyn Fn(&mut App, &str, &mut Tx)>;

/// Out past a badge, which sits where the first hover button rests.
pub(crate) const PAST_BADGE: f32 = 28.0;

/// A 28px button beside a message, seen while the group round it is hovered,
/// and always by the keyboard.
pub(crate) fn hover_button(look: &Look, name: &'static str, glyph: &'static rune::Icon, open: bool) -> El {
    let c = &look.c;
    let e = row()
        .key(name)
        .role("button")
        .label(name)
        .size(28.0, 28.0)
        .shrink_by(0.0)
        .center()
        .radius(radius::MD)
        .cursor(rune::Cursor::Pointer)
        .hover_fill(look.var("--accent"))
        .hover_group_pointer()
        .child(
            icon(glyph, 16.0)
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .group_motion(kit::TRANSITION, kit::TRANSITION),
        );
    let e = if open {
        e
    } else {
        e.group_opacity(0.0, 1.0).group_motion(kit::TRANSITION, kit::TRANSITION)
    };
    kit::focus_ring(look, e)
}

/// The button that opens the set, beside the message `id`.
pub fn react_button(app: &App, id: &str, current: Option<&str>, react: React) -> El {
    let look = app.look();
    let key = format!("react-{id}");
    let open = app.menu(&key);
    if let Some(open) = open {
        let at = At::Key(key.clone(), Side::Bottom);
        debug_assert!(matches!(open.at, At::Key(..)));
        // Its own key, or the focus it takes as it opens goes to the button.
        let menu = Menu::new(format!("{key}/set"), at, set(current, react)).across();
        let menu = menu.auto_width().min_width(0.0);
        let menu = menu.align(Align::Start).modal(false).no_focus_return();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _: &mut Tx| app.menu = None));
    }
    let of = key.clone();
    let e = hover_button(look, "React", &lucide::SMILE_PLUS, open.is_some())
        .key(key)
        .offset(if current.is_some() { PAST_BADGE } else { 0.0 }, 0.0);
    kit::menu_trigger(e, move |app: &mut App, _: &mut Tx| {
        app.open_menu(of.clone(), At::Key(of.clone(), Side::Bottom))
    })
}

/// The whole set.
fn set(current: Option<&str>, react: React) -> Vec<Entry<App>> {
    const GLYPH: TextStyle = TextStyle::new(18.0, 400.0).lh(18.0);
    let items = REACTIONS.iter().map(|(emoji, label)| {
        let (react, picked) = (react.clone(), current == Some(emoji));
        let drawn = row().size(32.0, 32.0).center().child(text(*emoji).font(GLYPH));
        let item = Item::new(*label).drawn(drawn).lit(picked).pointer();
        let item = item.on_select(move |app: &mut App, tx: &mut Tx| {
            if !picked {
                react(app, emoji, tx);
            }
        });
        item.into()
    });
    items.collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, col};
    use serde_json::json;
    use ui_base::store::fixture::event_json;

    use super::*;

    #[test]
    fn keeps_the_readers_newest_reaction_per_message_and_leaves_the_bots_out() {
        let react = |on: &str, emoji: &str, by_user: bool| json!({ "type": "reaction", "messageId": on, "emoji": emoji, "byUser": by_user });
        let log = [
            react("ask", "👀", false),
            react("done", "👍", true),
            react("done", "❤️", true),
            react("more", "😂", true),
        ];
        let read = |(i, p): (usize, &serde_json::Value)| {
            let e = event_json("s", &format!("e{i}"), i as u64, p.clone());
            Arc::new(serde_json::from_value(e).expect("an event"))
        };
        let events: Vec<Event> = log.iter().enumerate().map(read).collect();
        let want = [("done", "❤️"), ("more", "😂")].map(|(k, v)| (k.to_string(), v.to_string()));
        assert_eq!(reader_reactions(&events), HashMap::from(want));
    }

    #[test]
    fn an_emoji_from_a_later_server_names_itself() {
        assert_eq!((label("🎉"), label("🦀")), ("Celebrating", "🦀"));
    }

    #[test]
    fn opened_by_the_pointer_the_arrows_pick_an_emoji() {
        fn view(app: &App, cx: &mut Cx<App>) -> El {
            cx.web_focus();
            let react: React = Rc::new(|app, emoji, _| *app.part_mut::<String>() += emoji);
            let button = react_button(app, "m", None, react);
            col().w_full().h_full().child(button).children(app.take_layer())
        }
        let mut rt = Runtime::new(App::bare(), view, (400.0, 300.0), Env::new(true, 1.0));
        let wait = |rt: &mut Runtime<App>| {
            for _ in 0..20 {
                rt.frame(1.0 / 60.0);
            }
        };
        wait(&mut rt);
        rt.pointer_move(14.0, 14.0);
        rt.pointer_down(14.0, 14.0);
        rt.pointer_up(14.0, 14.0);
        wait(&mut rt);
        for key in [Key::Down, Key::Down, Key::Left, Key::Enter] {
            let mods = Mods::default();
            rt.key(KeyEvent { key, mods });
            wait(&mut rt);
        }
        assert_eq!(rt.state.part::<String>().map(String::as_str), Some("👎"));
        assert!(rt.state.menu.is_none());
    }
}
