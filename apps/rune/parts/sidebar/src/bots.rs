//! The bots' inbox: a face, a name and the last thing said, one row a bot.

use rune::{El, TextStyle, Tx, col, el, oklch, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::store::SessionStatus;
use ui_base::store::time::relative;
use ui_base::theme::Palette;
use ui_base::{Action, App, Page, faces, fade, radius, type_};

use crate::pressable;

const FACE: f32 = 32.0;

pub fn bots(app: &App) -> Option<El> {
    if app.store.bots.is_empty() {
        return None;
    }
    Some(
        col()
            .px(8.0)
            .pt(16.0)
            .gap(1.0)
            .children(app.store.bots.iter().map(|bot| bot_row(app, bot))),
    )
}

fn bot_row(app: &App, bot: &Bot) -> El {
    let look = app.look();
    let c = &look.c;
    let chat = app.store.bot_session(bot);
    let status = chat.map(|s| app.store.status(s)).unwrap_or_default();
    let asking = chat.is_some_and(|s| app.store.asking(&s.session_id));
    let preview = chat.and_then(|s| app.store.previews.get(&s.session_id));
    let replies = preview.map_or(0, |p| p.replies);
    let unread = status == SessionStatus::Completed || replies > 0;
    let active = app.nav.page == Page::Task && chat.is_some() && app.nav.session == chat.map(|s| s.session_id.clone());

    let mood = match (status, asking) {
        (SessionStatus::InProgress, _) => faces::Mood::Working,
        (_, true) => faces::Mood::Alive(0.5),
        _ if unread => faces::Mood::Alive(0.0),
        _ => faces::Mood::Idle,
    };
    let own = bot.avatar.as_ref();
    let avatar = own.map_or_else(
        || faces::Avatar::seeded(&bot.id),
        |a| faces::Avatar {
            shape: a.shape.clone(),
            hue: a.hue as f32,
            colour: a.colour.clone(),
        },
    );
    let mut face = faces::bot_face(look, &avatar, FACE, mood);
    let mut holder = el().size(FACE, FACE);
    // Dray's own palette marks unread in its own colours; the others in ink.
    let (fill, ink) = match (look.palette, look.dark) {
        (Palette::Default, false) => (c.accent_add, rune::Color::WHITE),
        (Palette::Default, true) => (oklch(0.55, 0.2, 25.0), rune::Color::WHITE),
        _ => (c.foreground, c.background),
    };
    let badge = if asking {
        Some((10.0, c.accent_command, None))
    } else if unread && replies > 0 {
        Some((16.0, fill, Some(replies.to_string())))
    } else {
        unread.then_some((10.0, fill, None))
    };
    if let Some((size, fill, count)) = badge {
        // A hole in the face rather than a ring, which has no colour to be on glass.
        let centre = FACE + 2.0 - size / 2.0;
        face = face.cutout_circle([centre, centre], size / 2.0 + 1.5, size / 2.0 + 2.0);
        let font = TextStyle {
            size: 10.0,
            line_height: size,
            ..type_::semibold(type_::TINY)
        };
        let name = count.as_ref().map_or("Unread".to_string(), |n| format!("{n} unread"));
        let dot = row()
            .size(size, size)
            .center()
            .radius(size / 2.0)
            .fill(fill)
            .role("img")
            .label(if asking { "Waiting for you".into() } else { name })
            .children(count.map(|n| text(n).font(font).color(ink)));
        holder = holder
            .child(face)
            .child(dot.absolute(centre - size / 2.0, centre - size / 2.0));
    } else {
        holder = holder.child(face);
    }

    let name = if unread { type_::medium(type_::UI) } else { type_::UI };
    let mut head = row().w_full().gap(8.0).items_center().child(
        text(bot.name.clone())
            .font(name)
            .color(c.foreground)
            .truncate()
            .grow(1.0),
    );
    if let Some(s) = chat {
        let when = relative(&s.modified, app.now);
        head = head.child(text(when).font(type_::TINY).color(fade(c.muted_foreground, 0.7)));
    }
    let said = preview.and_then(|p| p.text.clone()).filter(|t| !t.is_empty());
    let said = said.or_else(|| chat.is_none().then(|| bot.greeting.last().cloned()).flatten());
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(head)
        .children(said.map(|line| text(line).font(type_::UI).color(fade(c.foreground, 0.7)).truncate()));

    let accent = look.sidebar_selected();
    let mut e = row()
        .key(format!("bot/{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .h(44.0)
        .w_full()
        .pl(4.0)
        .pr(5.0)
        .gap(8.0)
        .items_center()
        .radius(radius::MD)
        .cursor(rune::Cursor::Pointer)
        .child(holder)
        .child(words);
    e = if active {
        e.fill(accent)
    } else {
        e.hover_fill(fade(accent, 0.5))
    };
    let open = chat.map(|s| s.session_id.clone());
    pressable(app, e).on_press(move |app: &mut App, tx: &mut Tx| {
        if let Some(id) = open.clone() {
            app.act(Action::Open(id), tx);
        }
    })
}
