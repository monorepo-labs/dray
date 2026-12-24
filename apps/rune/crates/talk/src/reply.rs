//! Replying to a message (`Replies.tsx`, `lib/replyTarget.ts`).

use std::rc::Rc;

use rune::{Cursor, El, Tx, el, icon, row, text};
use ui_base::dray_core::events::ReplyRef;
use ui_base::faces::{Avatar, Face};
use ui_base::icons::lucide;
use ui_base::kit::{self, question_glyph};
use ui_base::theme::fade;
use ui_base::{Action, App, radius, shell::COLUMN, take_reply, type_};

use crate::lit::lit;
use crate::reactions::{PAST_BADGE, hover_button};
use crate::swipe::swipe_reply;

/// What a Reply button does. Absent where nothing can be sent: a settled chat.
pub type Reply = Rc<dyn Fn(&mut App, &mut Tx)>;

/// Puts `reply` in `session`'s composer, replacing any earlier one, and the
/// caret with it.
pub fn set_reply(app: &mut App, session: &str, reply: ReplyRef, tx: &mut Tx) {
    ui_base::set_reply(app, session, reply);
    app.act(Action::FocusComposer, tx);
}

/// The hover button beside a message's React. `past` where the reader's badge
/// sits in its way.
pub fn reply_button(app: &App, past: bool, reply: Reply) -> El {
    hover_button(app.look(), "Reply", &lucide::REPLY, false)
        .offset(if past { PAST_BADGE } else { 0.0 }, 0.0)
        .on_press(move |app: &mut App, tx: &mut Tx| reply(app, tx))
}

/// A task chat's message, which has no bubble: Reply rides out to its right on
/// hover, so the text never moves for it. `pane` is how wide the chat is: 36
/// points out needs it 12 wider than the column, and in a narrower one the
/// button tucks into the gutter. `name` is the row's own.
pub fn reply_beside(
    app: &App,
    (event, name): (&str, &str),
    scroller: &str,
    pane: f32,
    body: El,
    reply: Option<Reply>,
) -> El {
    // Rune takes no width from a negative margin, so what is bordered reaches
    // past the words from behind them.
    let out = |by: f32| Some(-by);
    let ring = el().key("ring").pin(out(8.0), out(4.0), out(8.0), out(4.0)).inert();
    let group: Rc<str> = format!("{scroller}/{event}").into();
    let e = row()
        .key(name.to_string())
        .w_full()
        .hover_group_shared(group.clone())
        .child(body.w_full().shrink())
        .child(lit(app, event, radius::LG, ring));
    let Some(reply) = reply else { return e };
    let out = if pane > COLUMN + 24.0 { -36.0 } else { -24.0 };
    // Rune finds nothing under the pointer in what is wholly clear, and a group
    // ends at its own edge: this holds it over the button and on the way there.
    let reach = row().key("reach").hover_group_shared(group).size(-out, 28.0);
    let e = e.child(reach.pin(None, Some(0.0), Some(out), None));
    let button = reply_button(app, false, reply.clone()).pin(None, Some(0.0), Some(out), None);
    swipe_reply(app, event, scroller, e.child(button), reply)
}

/// Who or what a reply points at, small ahead of its text: the triangle for a
/// question, the task's face for a task, nothing for a message.
fn mark(app: &App, reply: &ReplyRef, size: f32) -> Option<El> {
    let look = app.look();
    if reply.question_id.is_some() {
        return Some(question_glyph(look, size).scale(1.18).shrink_by(0.0));
    }
    let task = reply.task_id.as_ref()?;
    let face = Face::new(task.clone(), Some(&Avatar::seeded(task)));
    Some(face.size(size).still().key("mark").el(look).shrink_by(0.0))
}

/// The composer's strip while `session` replies: what to, and a cross to stop.
/// `None` while it replies to nothing.
pub fn reply_strip(app: &App, session: &str) -> Option<El> {
    let reply = ui_base::reply(app, session)?;
    let look = app.look();
    let c = &look.c;
    let of = session.to_string();
    let words = |s: &str, ink| text(s.to_string()).font(type_::UI).color(ink).truncate();
    let said = match &reply.need {
        Some(_) => words(&reply.text, fade(c.foreground, 0.85)).shrink_by(0.0),
        None => words(&reply.text, fade(c.foreground, 0.7)).shrink(),
    };
    let need = reply.need.as_ref();
    let need = need.map(|need| words(need, c.muted_foreground).grow(1.0).shrink());
    let cross = row()
        .key("stop")
        .role("button")
        .label("Stop replying")
        .size(24.0, 24.0)
        .shrink_by(0.0)
        .center()
        .radius(radius::MD)
        .cursor(Cursor::Pointer)
        .hover_fill(look.var("--accent"))
        .hover_group_pointer()
        .child(
            icon(&lucide::X, 12.0)
                .color(c.muted_foreground)
                .group_color(c.foreground),
        )
        .on_press(move |app: &mut App, tx: &mut Tx| {
            take_reply(app, &of);
            app.act(Action::FocusComposer, tx);
        });
    let gap = need.is_none().then(|| row().grow(1.0).ml(-8.0));
    Some(
        row()
            .key("reply-strip")
            .w_full()
            .h(32.0)
            .gap(8.0)
            .items_center()
            .radius(radius::XL)
            .fill(fade(c.muted, 0.5))
            .pl(8.0)
            .pr(4.0)
            .child(icon(&lucide::REPLY, 14.0).color(c.muted_foreground).shrink_by(0.0))
            .children(mark(app, reply, 20.0))
            .child(said)
            .children(need)
            .children(gap)
            .child(kit::focus_ring(look, cross)),
    )
}

/// The least width a quote of `reply` asks its bubble for: all its words in a line.
pub fn quote_width(reply: &ReplyRef) -> f32 {
    // Its line breaks are drawn as spaces.
    let line = ui_base::store::one_line(&reply.text);
    let words = rune::text::measure(&line, &[], type_::UI, None).0;
    let marked = reply.question_id.is_some() || reply.task_id.is_some();
    // Its padding, less what it reaches past the bubble's words.
    words + 8.0 + if marked { 22.0 } else { 0.0 }
}

/// The quote at the top of a sent reply's bubble, in the bubble's own `ink`. A
/// press jumps to the original where `jump` can.
pub fn reply_quote(app: &App, reply: &ReplyRef, ink: rune::Color, jump: Option<Reply>) -> El {
    let look = app.look();
    let fill = row()
        .grow(1.0)
        .shrink()
        .gap(6.0)
        .items_center()
        .radius(radius::LG)
        .fill(fade(ink, 0.1))
        .px(8.0)
        .py(4.0)
        .children(mark(app, reply, 16.0))
        .child(
            kit::swept(text(reply.text.clone()))
                .cursor(Cursor::Pointer)
                .font(type_::UI)
                .color(ink)
                .truncate()
                .grow(1.0)
                .shrink(),
        );
    // The press and the group stand round what they brighten: an element is
    // never in its own group.
    let e = row()
        .key("quote")
        .role("button")
        .label(reply.text.clone())
        .mx(-4.0)
        .mb(6.0)
        .radius(radius::LG);
    let Some(jump) = jump else {
        return e.child(fill.layer_opacity(0.85)).disabled(true).inert();
    };
    let fill = fill
        .group_opacity(0.85, 1.0)
        .group_motion(kit::TRANSITION, kit::TRANSITION)
        .hover_fill(fade(ink, 0.16))
        .hover_motion(kit::TRANSITION, kit::TRANSITION);
    let e = e
        .child(fill)
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, tx: &mut Tx| jump(app, tx));
    kit::focus_ring(look, e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to(text: &str) -> ReplyRef {
        ReplyRef {
            event_id: Some(text.into()),
            text: text.into(),
            question_id: None,
            task_id: None,
            need: None,
        }
    }

    #[test]
    fn a_quote_asks_for_all_its_lines_as_one() {
        // The fonts first, or another test may load them between two measures.
        let _app = ui_base::offscreen(App::bare());
        let width = |words: &str| quote_width(&to(words));
        assert_eq!(width("Two lines\n\nof words"), width("Two lines of words"));
        assert!(width("Two lines\nof words") > width("Two lines"));
    }

    #[test]
    fn each_session_replies_to_its_own_newest() {
        let mut app = App::bare();
        let tx = &mut Tx::default();
        set_reply(&mut app, "a", to("one"), tx);
        set_reply(&mut app, "a", to("two"), tx);
        set_reply(&mut app, "b", to("three"), tx);
        assert_eq!(ui_base::reply(&app, "a").map(|r| r.text.as_str()), Some("two"));
        assert_eq!(take_reply(&mut app, "a").map(|r| r.text), Some("two".into()));
        assert!(ui_base::reply(&app, "a").is_none(), "sent, and gone");
        assert_eq!(ui_base::reply(&app, "b").map(|r| r.text.as_str()), Some("three"));
    }
}
