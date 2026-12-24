//! The reader's own words: a sent prompt, and one still waiting its turn
//! (`UserMessage.tsx`, `QueuedMessages.tsx`, `ClampedBody.tsx`).
//!
//! Mentions, paths, issues and links are drawn plain until `crates/text` can
//! mark them, and pictures as the word until `crates/pictures` can draw one.

use rune::{Color, Cursor, El, Tx, col, icon, row, text};
use serde_json::Value;
use ui_base::dray_core::events::{AgentEventPayload as P, MessageSender};
use ui_base::dray_core::harness::Harness;
use ui_base::icons::lucide;
use ui_base::{Action, App, Shortcut, faces, keycaps, kit, type_};
use ui_turns::{Event, relay};

use crate::State;

/// Greptile Green. Its commands are the one brand a bubble wears (`lib/pluginBrand.ts`).
const GREPTILE: u32 = 0x28e99f;

/// The brand a prompt's command belongs to: `/greptile`, `/greptile:review` and its skills.
fn brand(body: &str) -> Option<Color> {
    let name = body
        .strip_prefix('/')?
        .split(char::is_whitespace)
        .next()?
        .to_lowercase();
    let plugin = name.split(':').next()?;
    matches!(plugin, "greptile" | "greploop" | "cli-review" | "check-pr").then(|| Color::srgb(GREPTILE))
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
pub fn prompt(app: &App, event: &Event) -> El {
    let P::UserMessage {
        text: said,
        images,
        from,
        ..
    } = &event.payload
    else {
        return rune::el();
    };
    let body = body(said, from.as_ref());
    let bubble = (!body.is_empty()).then(|| bubble(app, &event.id, &body, relay::clamp_lines(from.as_ref()), true));
    col()
        .w_full()
        .items_end()
        .gap(6.0)
        .children(from.as_ref().map(|from| sender(app, &event.id, from)))
        .children((!images.is_empty()).then(|| pictures(app, images.len())))
        .children(bubble)
}

/// The pictures sent with a prompt, as words for now.
fn pictures(app: &App, count: usize) -> El {
    let c = app.look().c.muted_foreground;
    let one = |_| {
        let word = text("image").font(type_::CHAT).color(c);
        let mark = icon(&lucide::IMAGE, 14.0).color(c);
        row().gap(6.0).items_center().child(mark).child(word)
    };
    row().wrap().justify_end().gap(8.0).children((0..count).map(one))
}

/// Whether a file goes to the agent as a picture (`attachments::image_mime`).
fn is_picture(path: &str) -> bool {
    let kind = path.rsplit_once('.').map(|(_, kind)| kind.to_lowercase());
    kind.is_some_and(|k| ["png", "jpg", "jpeg", "gif", "webp"].contains(&k.as_str()))
}

/// Who a relayed message came from: a press opens their chat.
fn sender(app: &App, id: &str, from: &MessageSender) -> El {
    let look = app.look();
    let bot = from
        .bot_id
        .as_ref()
        .and_then(|id| app.store.bots.iter().find(|b| &b.id == id));
    let face = bot.and_then(|b| b.avatar.as_ref()).map_or_else(
        || faces::Avatar::seeded(bot.map_or(&from.session_id, |b| &b.id)),
        |a| faces::Avatar {
            shape: a.shape.clone(),
            hue: a.hue as f32,
            colour: a.colour.clone(),
        },
    );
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
        .child(faces::bot_face(look, &face, 16.0, faces::Mood::default()))
        .child(name)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let id = session.clone();
            app.act(Action::OpenTask { id, alone: false }, tx)
        });
    kit::focus_ring(look, e)
}

/// The bubble, its words cut to `lines` until the reader opens it.
fn bubble(app: &App, id: &str, body: &str, lines: usize, raised: bool) -> El {
    let look = app.look();
    let brand = brand(body);
    let own = look.bubble("background");
    let fill = brand.or(own).unwrap_or(look.c.card);
    let ink = match brand {
        // `--brand-ink`: the brand a fifth into black.
        Some(brand) => ui_base::theme::mix(brand, 0.2, Color::BLACK),
        None => look.bubble("color").unwrap_or(look.var("--card-foreground")),
    };
    let max = widest(app);
    let height = rune::text::measure(body, &[], type_::CHAT, Some(max - 24.0)).1;
    let clipped = height > type_::CHAT.line_height * (lines as f32 + 0.5);
    let open = app.part::<State>().is_some_and(|s| s.opened.contains(id));
    let words = text(body.to_string())
        .font(type_::CHAT)
        .color(ink)
        .wrap_anywhere()
        .selectable(true);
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
    let shadow = if raised && own.is_none() {
        look.shadow("--shadow-card")
    } else {
        Vec::new()
    };
    kit::shadows(col(), shadow)
        .max_w(max)
        .px(12.0)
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
    pictures: usize,
}

/// What waits on `session`'s turn, oldest first. Dray's own prompts draw nothing.
pub fn queued(app: &App, session: &str) -> Vec<Queued> {
    let list = app.store.queued.get(session).and_then(|q| q.as_array());
    let pictures = |paths: &Value| {
        let paths = paths.as_array().into_iter().flatten();
        paths.filter(|p| p.as_str().is_some_and(is_picture)).count()
    };
    let row = |q: &Value| {
        if q["hidden"].as_bool() == Some(true) {
            return None;
        }
        let from: Option<MessageSender> = serde_json::from_value(q["from"].clone()).ok();
        Some(Queued {
            id: q["id"].as_str()?.into(),
            body: body(q["text"].as_str()?, from.as_ref()),
            lines: relay::clamp_lines(from.as_ref()),
            pictures: pictures(&q["attachmentPaths"]),
        })
    };
    list.into_iter().flatten().filter_map(row).collect()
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
    let rows = held.iter().enumerate().map(|(i, q)| {
        let sent = (q.pictures > 0).then(|| pictures(app, q.pictures));
        let said = (!q.body.is_empty()).then(|| bubble(app, &q.id, &q.body, q.lines, false));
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
