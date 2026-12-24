//! The reader's own words: a sent prompt, and one still waiting its turn
//! (`UserMessage.tsx`, `QueuedMessages.tsx`, `ClampedBody.tsx`).

use rune::{Align, Cursor, El, Tx, col, icon, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::events::{AgentEventPayload as P, MessageSender};
use ui_base::dray_core::harness::Harness;
use ui_base::icons::lucide;
use ui_base::{Action, App, Shortcut, faces, keycaps, kit, type_};
use ui_pictures::{Picture, Side, image_row};
use ui_turns::{Event, relay};

use crate::State;
use crate::body::Said;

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
fn widest(app: &App) -> f32 {
    crate::column_width(app) * 0.85
}

/// A sent prompt.
pub fn prompt(app: &App, session: &str, event: &Event) -> El {
    let P::UserMessage {
        text: said,
        images,
        issues,
        from,
        cwd,
        ..
    } = &event.payload
    else {
        return rune::el();
    };
    let look = app.look();
    let body = body(said, from.as_ref());
    let own = app.store.session(session).map(|s| s.cwd.as_str());
    let said = Said {
        session,
        cwd: cwd.as_deref().or(own).filter(|cwd| !cwd.is_empty()),
        issues,
        held: false,
    };
    let bubble = (!body.is_empty()).then(|| {
        let lines = relay::clamp_lines(from.as_ref());
        let (words, cwd) = (body.clone(), said.cwd.map(String::from));
        let server = app.store.server_of(session).to_string();
        let e = bubble(app, &event.id, &body, lines, &said);
        // Which of the files it may name are there, asked as it comes on screen.
        e.on_mount(move |app: &mut App, tx: &mut Tx| {
            ui_attachments::ask_sent_files(app, &words, cwd.as_deref(), &server, tx);
        })
    });
    let server = app.store.server_of(session);
    let pictures: Vec<_> = images.iter().filter_map(Picture::of).map(|p| p.on(server)).collect();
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
        .children(from.as_ref().map(|from| sender(app, &event.id, from)))
        .children(sent(app, session, &event.id, &pictures))
        .children(bubble)
        .children((0..missing).map(|_| lost(app)))
        .children(uploading)
}

fn sent(app: &App, session: &str, id: &str, pictures: &[Picture]) -> Option<El> {
    let id = format!("{id}/pictures");
    image_row(app, &id, Some(&crate::root(session)), pictures, Side::Sent)
}

/// A picture whose file is gone, named: a broken frame says nothing of what was sent.
fn lost(app: &App) -> El {
    let c = app.look().c.muted_foreground;
    let word = text("image").font(type_::CHAT).color(c);
    let mark = icon(&lucide::IMAGE, 14.0).color(c);
    row().gap(6.0).items_center().child(mark).child(word)
}

/// Whether a file goes to the agent as a picture (`attachments::image_mime`).
fn is_picture(path: &str) -> bool {
    let kind = path.rsplit_once('.').map(|(_, kind)| kind.to_lowercase());
    kind.is_some_and(|k| ["png", "jpg", "jpeg", "gif", "webp"].contains(&k.as_str()))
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
fn sender(app: &App, id: &str, from: &MessageSender) -> El {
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
    let session = from.session_id.clone();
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
        .max_w(widest(app))
        .gap(4.0)
        .items_center()
        .child(face)
        .child(name)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let id = session.clone();
            app.act(Action::OpenTask { id, alone: false }, tx)
        });
    kit::focus_ring(look, e)
}

/// The bubble, its words cut to `lines` until the reader opens it.
fn bubble(app: &App, id: &str, body: &str, lines: usize, said: &Said) -> El {
    let look = app.look();
    let brand = brand(body);
    let on = |property: &str| match brand {
        Some(brand) => look.branded_bubble(brand, property),
        None => look.bubble(property),
    };
    let own = on("background");
    let fill = own.unwrap_or(look.c.card);
    let ink = on("color").unwrap_or(look.var("--card-foreground"));
    let max = widest(app);
    let run = said.run(app, &said.segments(app, body), ink, |name| {
        on(name).unwrap_or(look.var(name))
    });
    // Words that wrap give a box all the width it may take, as in a page, and not
    // only what their longest line came to.
    let wraps = run.natural_width(type_::CHAT) > max - 24.0;
    let clipped = run.height(type_::CHAT, max - 24.0) > type_::CHAT.line_height * (lines as f32 + 0.5);
    let open = app.part::<State>().is_some_and(|s| s.opened.contains(id));
    let words = said.opens(run.build(type_::CHAT, ink, Align::Start, look));
    let words = if open || !clipped {
        words
    } else {
        words.max_lines(lines)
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
            .on_press(move |app: &mut App| app.part_mut::<State>().toggle(&id));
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
    box_.px(12.0)
        .py(8.0)
        .radius(12.0)
        .fill(fill)
        .child(words)
        .children(more)
}

/// A prompt held until the running turn can take it.
pub struct Queued {
    id: String,
    body: String,
    lines: usize,
    pictures: Vec<Picture>,
}

/// What waits on `session`'s turn, oldest first. Dray's own prompts draw nothing.
pub fn queued(app: &App, session: &str) -> Vec<Queued> {
    let list = app.store.queued.get(session).into_iter().flatten();
    let server = app.store.server_of(session);
    // The file here, where this app sent it over: the copy there may still be on its way.
    let shown = |path: &String| match ui_attachments::original_of(app, server, path) {
        Some(here) => Picture::file(here),
        None => Picture::file(path).on(server),
    };
    list.map(|q| &q.message)
        .filter(|q| !q.hidden)
        .map(|q| Queued {
            id: q.id.clone(),
            body: body(&q.text, q.from.as_ref()),
            lines: relay::clamp_lines(q.from.as_ref()),
            pictures: q.attachment_paths.iter().filter(|p| is_picture(p)).map(shown).collect(),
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

/// The held prompts, dimmed, with what Esc does under the newest.
pub fn waiting(app: &App, session: &str, held: &[Queued]) -> El {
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
        let sent = sent(app, session, &q.id, &q.pictures);
        let said = (!q.body.is_empty()).then(|| bubble(app, &q.id, &q.body, q.lines, &words_of));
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
            .children((i + 1 == held.len()).then(hint))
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
    fn only_what_an_agent_is_shown_counts_as_a_picture() {
        for path in ["/a/b.png", "shot.JPG", "a.b.webp"] {
            assert!(is_picture(path), "{path}");
        }
        for path in ["/a/notes.pdf", "/a.png/notes", "png", "a.svg"] {
            assert!(!is_picture(path), "{path}");
        }
    }

    #[test]
    fn a_typed_escape_breaks_the_line() {
        assert_eq!(body("one\\ntwo", None), "one\ntwo");
    }
}
