//! The bot's side of the chat: its bubble, and a message of its with what can
//! be done to one (`BotBubble`, `Reactable`).

use std::rc::Rc;

use rune::{El, Transition, Tx, col, row};
use ui_base::dray_core::events::{AgentEventPayload as P, ReplyRef};
use ui_base::theme::fade;
use ui_base::turns::Event;
use ui_base::{App, json, radius};
use ui_markdown::{Markdown, Paths};
use ui_talk::{React, Reply, lit, react_button, reaction_badge, reply_button, set_reply, swipe_reply};

use crate::{State, scroll};

/// The most of the reading column a message takes.
pub const WIDEST: f32 = 0.85;

const PAD: f32 = 12.0;
/// A hover button beside a bubble, and the gap ahead of it.
const BUTTON: f32 = 28.0 + 4.0;

/// The bot's words, as a messenger draws the other side: a bubble on the left,
/// quieter than the reader's own: the message `message`, drawn under `key`. At
/// most `widest` across.
pub fn bubble(
    app: &App,
    session: Option<&str>,
    (key, message): (&str, &str),
    said: &str,
    widest: f32,
    streaming: bool,
) -> El {
    let look = app.look();
    let own = look.element("bot-bubble", &[]).own_color("background");
    let words = Markdown::new(format!("{key}/said"), said)
        .message(message)
        .paths(Paths::Found)
        .width(widest - 2.0 * PAD)
        .hug()
        .streaming(streaming)
        .joined();
    let words = match session {
        Some(id) => words.session(app, id),
        None => words,
    };
    col()
        .key("bubble")
        .max_w(widest)
        .px(PAD)
        .py(8.0)
        .radius(radius::XL)
        .fill(own.unwrap_or(fade(look.c.muted, 0.5)))
        .transition(Transition::none())
        .child(words.render(app))
}

/// What the buttons beside a message in `session` leave of the column for it.
/// A settled chat has none.
fn widest(app: &App, session: &str, column: f32) -> f32 {
    let open = app.store.session(session).is_some_and(|s| !s.archived);
    column * WIDEST - if open { 2.0 * BUTTON } else { 0.0 }
}

/// A message still being written, standing as it will once it lands, in the room
/// its buttons will leave: landing moves nothing, and a selection stays.
pub fn writing(app: &App, session: &str, name: &str, said: &str, column: f32) -> El {
    let bubble = bubble(
        app,
        Some(session),
        (name, name),
        said,
        widest(app, session, column),
        true,
    );
    framed(name, column, bubble, None)
}

/// The row a message is, called `name`.
fn framed(name: &str, column: f32, bubble: El, badge: Option<El>) -> El {
    row()
        .key(name.to_string())
        .self_start()
        .max_w(column * WIDEST)
        .gap(4.0)
        .items_center()
        .child(row().shrink().child(bubble).children(badge))
}

/// One message of the bot's, with the reader's reaction to it in `mine`. Hover
/// brings the buttons that react and reply, but not in a settled chat.
///
/// A reaction lands on a message already read, so it must move nothing: the
/// badge sits out to the side, in the 15% no bubble reaches, and inside the
/// bubble's own height, which one line of text already gives it.
pub fn message(app: &App, session: &str, event: &Event, mine: Option<&str>, column: f32) -> Option<El> {
    let P::AssistantText { text, .. } = &event.payload else {
        return None;
    };
    let open = app.store.session(session).is_some_and(|s| !s.archived);
    let name = app.part::<State>().and_then(|s| s.landing.name(&event.id));
    let name = name.unwrap_or(&event.id);
    let most = widest(app, session, column);
    let bubble = bubble(app, Some(&event.session_id), (name, &event.id), text, most, false);
    let bubble = lit(app, &event.id, radius::XL, bubble);
    let badge = mine.map(|emoji| reaction_badge(app, emoji, true).pin(None, None, Some(-24.0), Some(0.0)));
    let e = framed(name, column, bubble, badge).hover_group_pointer();
    if !open {
        return Some(e);
    }
    let (of, id) = (event.session_id.clone(), event.id.clone());
    let react: React = Rc::new(move |app: &mut App, emoji, _: &mut Tx| {
        let args = json!({ "sessionId": of, "messageId": id, "emoji": emoji });
        app.call("react_to_message", args, |_, reply, _| {
            if let Err(e) = reply {
                log::warn!("could not react: {e:?}");
            }
        });
    });
    let (to, said) = (session.to_string(), (event.id.clone(), text.clone()));
    let reply: Reply = Rc::new(move |app: &mut App, tx: &mut Tx| {
        let reply = ReplyRef {
            event_id: Some(said.0.clone()),
            text: said.1.clone(),
            question_id: None,
            task_id: None,
            need: None,
        };
        set_reply(app, &to, reply, tx);
    });
    let e = e
        .child(react_button(app, &event.id, mine, react))
        .child(reply_button(app, mine.is_some(), reply.clone()));
    Some(swipe_reply(app, &event.id, &scroll::key(session), e, reply))
}
