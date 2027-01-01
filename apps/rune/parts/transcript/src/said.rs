//! The reader's own words: a sent prompt, and one still waiting its turn
//! (`UserMessage.tsx`, `QueuedMessages.tsx`, `ClampedBody.tsx`).

use std::rc::Rc;
use std::sync::Arc;

use rune::{Align, Cursor, El, Tx, col, icon, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::events::{AgentEventPayload as P, ImageRef, MessageSender, ReplyRef};
use ui_base::dray_core::harness::Harness;
use ui_base::icons::lucide;
use ui_base::store::images_of;
use ui_base::store::place::qualify;
use ui_base::{Action, App, Shortcut, faces, keycaps, kit, opens, type_};
use ui_pictures::{Picture, Root, Side, image_row};
use ui_talk::{Reply, lit, quote_width, reply_quote};
use ui_turns::{Event, relay};

use crate::body::Said;
use crate::{State, jump};

/// Greptile Green. Its commands are the one brand a bubble wears (`lib/pluginBrand.ts`).
const GREPTILE: &str = "#28e99f";

/// The brand a prompt's command belongs to: `/greptile`, `/greptile:review` and its skills.
fn brand(body: &str) -> Option<&'static str> {
    let name = body
        .strip_prefix('/')?
        .split(char::is_whitespace)
        .next()?
        .to_lowercase();
    let plugin = name.split(':').next()?;
    matches!(plugin, "greptile" | "greploop" | "cli-review" | "check-pr").then_some(GREPTILE)
}

/// What the bubble holds: no sender's prefix, and a `\n` an agent typed as two
/// characters turned back into a break.
fn body(said: &str, from: Option<&MessageSender>) -> String {
    relay::strip_sender(said, from).replace("\\n", "\n")
}

/// The most a bubble takes: 85% of the reading column.
fn widest(app: &App, session: &str) -> f32 {
    crate::column_width(app, session) * 0.85
}

/// A sent prompt.
pub fn prompt(app: &App, session: &str, event: &Event) -> El {
    let P::UserMessage {
        text: said,
        images,
        issues,
        from,
        cwd,
        reply_to,
        ..
    } = &event.payload
    else {
        return rune::el();
    };
    let look = app.look();
    let body = body(said, from.as_ref());
    let own = app.store.session(session).map(|s| s.cwd.as_str());
    // A fork's copied prompts name their folder as its server does.
    let there = cwd.as_deref().map(|cwd| qualify(cwd, app.store.server_of(session)));
    let said = Said {
        session,
        cwd: there.as_deref().or(own).filter(|cwd| !cwd.is_empty()),
        issues,
        held: false,
    };
    let bubble = (!body.is_empty()).then(|| {
        let lines = relay::clamp_lines(from.as_ref());
        let (words, cwd) = (body.clone(), said.cwd.map(String::from));
        let server = app.store.server_of(session).to_string();
        let e = bubble(app, &event.id, &body, lines, &said, reply_to.as_ref());
        // Which of the files it may name are there, asked as it comes on screen
        // and as its folder moves.
        let asks = rune::el().key(format!("files/{server}/{}", cwd.as_deref().unwrap_or_default()));
        let asks = asks
            .absolute(0.0, 0.0)
            .size(0.0, 0.0)
            .on_mount(move |app: &mut App, tx: &mut Tx| {
                ui_attachments::ask_sent_files(app, &words, cwd.as_deref(), &server, tx);
            });
        e.child(asks)
    });
    let pictures = pictures(app, session, event, images);
    let missing = images.len() - pictures.len();
    // Dimmed as a queued one is: the same message a moment early.
    let uploading = ui_attachments::send_progress(app, &event.id);
    let uploading = uploading.map(|part| {
        text(format!("Uploading {}%", (part * 100.0) as u32))
            .font(rune::TextStyle {
                features: "'tnum' 1",
                ..type_::UI
            })
            .color(look.c.muted_foreground)
            .mr(4.0)
    });
    let faint = if uploading.is_some() { 0.55 } else { 1.0 };
    col()
        .w_full()
        .items_end()
        .gap(6.0)
        .opacity(faint)
        .children(from.as_ref().map(|from| sender(app, session, &event.id, from)))
        .children(sent(app, Root::of(session, event).as_ref(), &event.id, &pictures))
        .children(bubble)
        .children((0..missing).map(|_| lost(app)))
        .children(uploading)
}

fn sent(app: &App, root: Option<&Root>, id: &str, pictures: &[Picture]) -> Option<El> {
    image_row(app, &format!("{id}/pictures"), root, pictures, Side::Sent)
}

/// The pictures sent with `event`. Kept while the event is, where one came as its
/// own bytes: those are megabytes to copy and hash, and the row may redraw often.
fn pictures(app: &App, session: &str, event: &Event, images: &[ImageRef]) -> Rc<[Picture]> {
    let server = app.store.server_of(session);
    let build = || images.iter().filter_map(Picture::of).map(|p| p.on(server)).collect();
    let Some(state) = app.part::<State>().filter(|_| images.iter().any(|i| i.url.is_some())) else {
        return build();
    };
    let (mut held, of) = (state.pictures.borrow_mut(), Arc::downgrade(event));
    if let Some((_, pictures)) = held.get(&event.id).filter(|(e, _)| e.ptr_eq(&of)) {
        return pictures.clone();
    }
    held.retain(|_, (e, _)| e.strong_count() > 0);
    let pictures: Rc<[Picture]> = build();
    held.insert(event.id.clone(), (of, pictures.clone()));
    pictures
}

/// A picture whose file is gone, named: a broken frame says nothing of what was sent.
fn lost(app: &App) -> El {
    let c = app.look().c.muted_foreground;
    let word = text("image").font(type_::CHAT).color(c);
    let mark = icon(&lucide::IMAGE, 14.0).color(c);
    row().gap(6.0).items_center().child(mark).child(word)
}

/// A bot's face, small and still.
pub fn face(app: &App, bot: &Bot) -> El {
    let avatar = bot.avatar.as_ref().map(|a| faces::Avatar {
        shape: a.shape.clone(),
        hue: a.hue as f32,
        colour: a.colour.clone(),
    });
    faces::Face::new(&bot.id, avatar.as_ref())
        .size(16.0)
        .still()
        .el(app.look())
}

/// Who a relayed message came from: a press opens their chat.
fn sender(app: &App, session: &str, id: &str, from: &MessageSender) -> El {
    let look = app.look();
    let bot = from
        .bot_id
        .as_ref()
        .and_then(|id| app.store.bots.iter().find(|b| &b.id == id));
    let face = match bot {
        Some(bot) => face(app, bot),
        None => faces::session_avatar(look, &from.session_id),
    };
    let title = match &from.machine {
        Some(machine) => format!("{} on {machine}", from.title),
        None => from.title.clone(),
    };
    let theirs = from.session_id.clone();
    let name = text(title.clone())
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .group_color(look.c.foreground)
        .truncate();
    let e = row()
        .key(format!("{id}/from"))
        .role("button")
        .label(title)
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .max_w(widest(app, session))
        .gap(4.0)
        .items_center()
        .child(face)
        .child(name)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let id = theirs.clone();
            app.act(Action::OpenTask { id, alone: false }, tx)
        });
    kit::focus_ring(look, e)
}

/// The bubble, its words cut to `lines` until the reader opens it, under a quote
/// of the message it answers.
fn bubble(app: &App, id: &str, body: &str, lines: usize, said: &Said, reply_to: Option<&ReplyRef>) -> El {
    let look = app.look();
    let brand = brand(body);
    let on = |property: &str| match brand {
        Some(brand) => look.branded_bubble(brand, property),
        None => look.bubble(property),
    };
    let own = on("background");
    let fill = own.unwrap_or(look.c.card);
    let ink = on("color").unwrap_or(look.var("--card-foreground"));
    let max = widest(app, said.session);
    let run = said.run(app, &said.segments(app, body), ink, |name| {
        on(name).unwrap_or(look.var(name))
    });
    // Words that wrap give a box all the width it may take, as in a page, and not
    // only what their longest line came to.
    let quoted = reply_to.map_or(0.0, quote_width);
    let wraps = run.natural_width(type_::CHAT).max(quoted) > max - 24.0;
    let clipped = run.height(type_::CHAT, max - 24.0) > type_::CHAT.line_height * (lines as f32 + 0.5);
    let open = app.part::<State>().is_some_and(|s| s.opened.contains(id));
    let words = said.opens(if open || !clipped {
        run.build(type_::CHAT, ink, Align::Start, look)
    } else {
        run.build_clamped(type_::CHAT, ink, (lines, max - 24.0), look)
    });
    let words = match own {
        Some(_) => words.selection_color(ui_markdown::Run::selected_on(ink)),
        None => words,
    };
    let more = clipped.then(|| {
        let (label, id) = (if open { "Show less" } else { "Show more" }, id.to_string());
        let e = text(label)
            .key("more")
            .font(type_::UI)
            .color(ink)
            .role("button")
            .expanded(open)
            .cursor(Cursor::Pointer)
            .self_start()
            .mt(4.0)
            .hover_group_pointer()
            .group_opacity(0.7, 1.0)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.part_mut::<State>().toggle(&id);
                opens(app, tx);
            });
        kit::focus_ring(look, e)
    });
    // Every palette that fills the bubble itself takes its shadow off too.
    let shadow = if !said.held && own.is_none() {
        look.shadow("--shadow-card")
    } else {
        Vec::new()
    };
    let box_ = kit::shadows(col(), shadow);
    let box_ = if wraps { box_.w(max) } else { box_.max_w(max) };
    // A quote is cut to its room, so it has to ask for what its words want.
    let box_ = if wraps || quoted == 0.0 {
        box_
    } else {
        box_.min_w((quoted + 0.5).ceil() + 24.0)
    };
    let quote = reply_to.map(|reply| {
        let session = said.session.to_string();
        let jump = reply
            .event_id
            .clone()
            .map(|to| Rc::new(move |app: &mut App, tx: &mut Tx| jump::start(app, &session, &to, tx)) as Reply);
        reply_quote(app, reply, ink, jump)
    });
    let e = box_
        .px(12.0)
        .py(8.0)
        .radius(12.0)
        .fill(fill)
        .children(quote)
        .child(words)
        .children(more);
    lit(app, id, 12.0, e)
}

/// A prompt held until the running turn can take it.
pub struct Queued {
    id: String,
    body: String,
    lines: usize,
    pictures: Rc<[Picture]>,
}

#[cfg(test)]
impl Queued {
    pub fn shares_pictures(&self, other: &Queued) -> bool {
        Rc::ptr_eq(&self.pictures, &other.pictures)
    }
}

/// What waits on `session`'s turn, oldest first. Dray's own prompts draw nothing.
/// Worked out again only when the chat moved, which a change to its queue does.
pub fn queued(app: &App, session: &str) -> Rc<[Queued]> {
    let build = |old: &[Queued]| {
        // Megabytes to copy and hash, and every event of the turn moves the chat.
        let kept = |q: &ui_turns::queue::Queued| {
            let old = old.iter().find(|o| o.id == q.message.id)?;
            let count = q
                .attachments
                .iter()
                .filter(|a| a.is_image && a.preview.is_some())
                .count();
            (old.pictures.len() == count).then(|| old.pictures.clone())
        };
        let list = app.store.queued.get(session).into_iter().flatten();
        let list = list.filter(|q| !q.message.hidden);
        list.map(|q| Queued {
            id: q.message.id.clone(),
            body: body(&q.message.text, q.message.from.as_ref()),
            lines: relay::clamp_lines(q.message.from.as_ref()),
            pictures: kept(q).unwrap_or_else(|| images_of(&q.attachments).iter().filter_map(Picture::of).collect()),
        })
        .collect()
    };
    let (Some(state), Some(chat)) = (app.part::<State>(), app.store.chats.get(session)) else {
        return build(&[]);
    };
    let mut held = state.queued.borrow_mut();
    if let Some((_, rows)) = held.get(session).filter(|(version, _)| *version == chat.version) {
        return rows.clone();
    }
    held.retain(|id, _| app.store.queued.contains_key(id));
    let rows: Rc<[Queued]> = build(held.get(session).map_or(&[], |(_, rows)| rows));
    held.insert(session.into(), (chat.version, rows.clone()));
    rows
}

/// What waits on `session`'s machine to wake, drawn while the transcript it will
/// join can't be read.
pub fn held(app: &App, session: &str) -> Vec<Queued> {
    let held = app.cloud.held_through_resume().into_iter();
    let held = held.filter(|h| h.key.as_deref() == Some(session));
    held.map(|h| Queued {
        id: h.id,
        body: body(&h.message, None),
        lines: relay::clamp_lines(None),
        pictures: Rc::from([]),
    })
    .collect()
}

/// Whether the agent can be told to take the queue at once. Only these two:
/// the rest read a prompt sent mid-turn at their next step.
pub fn sends_now(app: &App, session: &str) -> bool {
    let of = app.store.session(session);
    of.is_some_and(|s| matches!(s.harness, Harness::Fx | Harness::OpenCode))
}

/// Stops the turn, which sends what it held.
pub fn send_now(app: &mut App, session: &str) {
    app.send("interrupt_session", serde_json::json!({ "sessionId": session }));
}

/// The held prompts, dimmed, with what Esc does under the newest where it does it.
pub fn waiting(app: &App, session: &str, held: &[Queued], hints: bool) -> El {
    let look = app.look();
    let quiet = ui_base::theme::fade(look.c.muted_foreground, 0.6);
    let words = |s: String| text(s).font(type_::UI).color(quiet);
    let hint = || {
        let now = sends_now(app, session).then(|| {
            let id = session.to_string();
            let mut caps = keycaps(app, Shortcut::QueueSend);
            // Return is the composer's own glyph, a few pixels below.
            let enter = caps.pop_if(|c| c == "⏎");
            let enter = enter.map(|_| {
                let mark = icon(&lucide::CORNER_DOWN_LEFT, 12.0).color(quiet);
                mark.group_color(look.c.foreground)
            });
            let caps = (!caps.is_empty()).then(|| words(caps.concat()).group_color(look.c.foreground));
            let bound = caps.is_some() || enter.is_some();
            let chord = bound.then(|| {
                let chord = row().ml(2.0).items_center().opacity(0.7);
                chord.children(caps).children(enter)
            });
            let e = row()
                .key("now")
                .role("button")
                .label("Send now")
                .gap(2.0)
                .items_center()
                .radius(ui_base::radius::SM)
                .hover_group_pointer()
                .child(words("Now".into()).group_color(look.c.foreground))
                .children(chord)
                .on_press(move |app: &mut App| send_now(app, &id));
            kit::focus_ring(look, e)
        });
        let dot = now.is_some().then(|| words("·".into()));
        row()
            .pr(4.0)
            .gap(6.0)
            .items_center()
            .children(now)
            .children(dot)
            .child(words("Esc to cancel".into()))
    };
    let words_of = Said {
        session,
        cwd: None,
        issues: &[],
        held: true,
    };
    let rows = held.iter().enumerate().map(|(i, q)| {
        let sent = sent(app, Some(&Root::chat(session)), &q.id, &q.pictures);
        let said = (!q.body.is_empty()).then(|| bubble(app, &q.id, &q.body, q.lines, &words_of, None));
        col()
            .key(q.id.clone())
            .w_full()
            .items_end()
            .gap(4.0)
            .child(
                col()
                    .w_full()
                    .items_end()
                    .gap(6.0)
                    .opacity(0.55)
                    .children(sent)
                    .children(said),
            )
            .children((hints && i + 1 == held.len()).then(hint))
    });
    col().w_full().items_end().gap(6.0).children(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plugins_own_commands_wear_its_colour() {
        for said in [
            "/greptile",
            "/greptile:review this",
            "/GREPLOOP 12",
            "/check-pr\nplease",
        ] {
            assert!(brand(said).is_some(), "{said}");
        }
        for said in ["/greptiles", "greptile", "/ greptile", "/compact", "run /greploop"] {
            assert!(brand(said).is_none(), "{said}");
        }
    }

    #[test]
    fn a_typed_escape_breaks_the_line() {
        assert_eq!(body("one\\ntwo", None), "one\ntwo");
    }
}
