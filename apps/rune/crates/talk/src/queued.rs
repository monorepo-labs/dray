//! Prompts typed into a running turn that the app still holds
//! (`QueuedMessages.tsx`): the bubble each will have, dimmed. The one drawing
//! for every chat; a task's still has its own in `parts/transcript`.

use rune::{Color, El, col, icon, row, text};
use ui_base::dray_core::harness::Harness;
use ui_base::icons::lucide;
use ui_base::store::place::{LOCAL, qualify, server_of};
use ui_base::theme::fade;
use ui_base::turns::relay::{clamp_lines, strip_sender};
use ui_base::{App, Shortcut, keycaps, kit, radius, type_};
use ui_markdown::{Ink, Run, inline_mark};
use ui_pictures::{Picture, Root, Side, image_row};
use ui_text::highlight::{Kind, Known, highlight_segments, split_mention, with_line_breaks};

use crate::commands::commands;
use crate::said::{Bubble, Paint, bubble};

/// Whether the agent can be told to take the queue at once. Only these two:
/// the rest read a prompt sent mid-turn at their next step.
fn sends_now(app: &App, session: &str) -> bool {
    let of = app.store.session(session);
    of.is_some_and(|s| matches!(s.harness, Harness::Fx | Harness::OpenCode))
}

/// Whether a file goes to the agent as a picture (`attachments::image_mime`).
fn is_picture(path: &str) -> bool {
    let kind = path.rsplit_once('.').map(|(_, kind)| kind.to_lowercase());
    kind.is_some_and(|k| ["png", "jpg", "jpeg", "gif", "webp"].contains(&k.as_str()))
}

/// What waits on `session`'s turn, oldest first, with what Esc does under the
/// newest while the chat is the open one. `None` where nothing does. Dray's own
/// prompts draw nothing. `column` is the reading column's width.
pub fn queued(app: &App, session: &str, column: f32, root: Option<&Root>) -> Option<El> {
    let held = app.store.queued.get(session).into_iter().flatten();
    let held: Vec<_> = held.filter(|q| !q.message.hidden).collect();
    let newest = held.len().checked_sub(1)?;
    let open = app.nav.session.as_deref() == Some(session);
    let look = app.look();
    let widest = column * 0.85;
    let server = app
        .store
        .session(session)
        .map_or(LOCAL, |s| server_of(&s.cwd))
        .to_string();
    let rows = held.iter().enumerate().map(|(i, q)| {
        let q = &q.message;
        let body = with_line_breaks(strip_sender(&q.text, q.from.as_ref()));
        let paths = q.attachment_paths.iter().filter(|p| is_picture(p));
        let pictures: Vec<_> = paths.map(|p| Picture::file(qualify(p, &server))).collect();
        let sent = image_row(app, &format!("{}/pictures", q.id), root, &pictures, Side::Sent);
        let said = (!body.is_empty()).then(|| {
            let paint = Paint::new(look, &body);
            let holds = Bubble {
                id: &q.id,
                lines: clamp_lines(q.from.as_ref()),
                widest,
                raised: false,
                quote: None,
                links: None,
            };
            bubble(app, holds, words(app, session, &body, &paint), &paint)
        });
        let message = col().w_full().items_end().gap(6.0).layer_opacity(0.55);
        col()
            .key(q.id.clone())
            .w_full()
            .items_end()
            .gap(4.0)
            .child(message.children(sent).children(said))
            .children((i == newest && open).then(|| hint(app, session)))
    });
    Some(col().w_full().items_end().gap(6.0).children(rows))
}

/// `body` in the marks its sent bubble will draw, with nothing to press yet.
fn words(app: &App, session: &str, body: &str, paint: &Paint) -> Run {
    let is_bot = |id: &str| app.store.bots.iter().any(|b| b.id == id);
    let issues = ui_issues::data(app).plugins();
    let is_tracker = |id: &str| issues.all().iter().any(|p| p.id == id);
    let known = Known {
        commands: commands(app, session),
        claims: &[],
        bot: &is_bot,
        tracker: &is_tracker,
    };
    let plain = Ink {
        keeps: true,
        ..Ink::new(type_::CHAT, paint.ink())
    };
    let mut run = Run::default();
    for segment in &highlight_segments(body, &known) {
        if inline_mark(&mut run, segment, &plain, paint.look) {
            continue;
        }
        let color = segment.kind.color().map_or(plain.color, |name| paint.token(name));
        let inked = Ink { color, ..plain };
        if segment.kind == Kind::Mention {
            let (dir, name) = split_mention(&segment.text);
            let dim = Ink {
                color: fade(color, 0.45),
                ..plain
            };
            run.push(&dir, &dim);
            run.push(&name, &inked);
        } else {
            run.push(&segment.text, &inked);
        }
    }
    run
}

/// What the keys do to the queue: "Now ⌘⏎ · Esc to cancel".
fn hint(app: &App, session: &str) -> El {
    let look = app.look();
    let quiet: Color = fade(look.c.muted_foreground, 0.6);
    let words = |s: String| text(s).font(type_::UI).color(quiet);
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
            .radius(radius::SM)
            .hover_group_pointer()
            .child(words("Now".into()).group_color(look.c.foreground))
            .children(chord)
            // Stops the turn, which sends what it held.
            .on_press(move |app: &mut App| app.send("interrupt_session", serde_json::json!({ "sessionId": id })));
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
}

#[cfg(test)]
mod tests {
    use ui_base::{fixture, json, offscreen};

    use super::*;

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
    fn the_keys_are_offered_in_the_open_chat_alone() {
        let mut app = App::bare();
        fixture::world(&mut app);
        let row = json!({ "id": "q", "sessionId": "bot-chat", "text": "next", "attachmentPaths": [] });
        app.store
            .event("queue_changed", &json!({ "sessionId": "bot-chat", "queued": [row] }));
        app.stage((600.0, 200.0), |app| {
            queued(app, "bot-chat", 560.0, None).unwrap_or_else(rune::el)
        });
        for (open, offers) in [("bot-chat", true), ("done", false)] {
            app.nav.session = Some(open.into());
            let mut window = offscreen(app);
            window.frame(0.1);
            let drawn = |words: &str| window.elements().iter().any(|e| e.text.as_deref() == Some(words));
            assert!(drawn("next"));
            assert_eq!(drawn("Esc to cancel"), offers, "with {open} open");
            app = window.state;
        }
    }
}
