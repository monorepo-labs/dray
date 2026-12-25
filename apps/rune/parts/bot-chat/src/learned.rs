//! What a turn taught the bot, one lesson a line (`LearnedLine`): it opens to
//! its diff, with Undo under that.

use rune::{Cursor, El, TextDecoration, TextStyle, Tx, col, row, text};
use ui_base::dray_core::events::LearnedFile;
use ui_base::icons::lucide;
use ui_base::kit::{self, Button, Size, Variant};
use ui_base::theme::fade;
use ui_base::{App, Reply, Value, json, radius, type_};
use ui_code::{CODE_THEME_KEY, CodeLook, Opened, Sides, diff_view};

use crate::State;
use crate::items::lesson_kind;

const SMALL: TextStyle = TextStyle::new(12.0, 400.0).lh(18.0);

/// What the reader opened of one lesson, and what became of it.
#[derive(Default)]
pub struct Lesson {
    /// Read once, on the first press.
    pub diff: Option<Sides>,
    pub open: bool,
    /// An undo is on its way.
    pub busy: bool,
    pub error: Option<String>,
    pub lines: Opened,
}

/// The diff `bot_learned_diff` answers with.
fn sides(reply: &Value) -> Option<Sides> {
    let of = |key: &str| reply[key].as_str().map(String::from);
    Some(Sides {
        path: of("path")?,
        old: of("before"),
        new: of("after")?,
    })
}

fn failed(reply: Reply) -> String {
    reply.map_or_else(
        |e| ui_base::error_text(&e),
        |_| "The server's answer made no sense.".into(),
    )
}

pub fn lesson<'a>(app: &'a mut App, key: &str) -> &'a mut Lesson {
    app.part_mut::<State>().lessons.entry(key.into()).or_default()
}

pub fn toggle(app: &mut App, key: &str, args: Value) {
    let lesson = lesson(app, key);
    if lesson.open {
        lesson.open = false;
        return;
    }
    lesson.error = None;
    if lesson.diff.is_some() {
        lesson.open = true;
        return;
    }
    let key = key.to_string();
    app.call("bot_learned_diff", args, move |app, reply, _| {
        let lesson = self::lesson(app, &key);
        match reply.as_ref().ok().and_then(sides) {
            Some(diff) => (lesson.diff, lesson.open) = (Some(diff), true),
            None => lesson.error = Some(failed(reply)),
        }
    });
}

fn undo(app: &mut App, key: &str, args: Value) {
    let lesson = lesson(app, key);
    (lesson.busy, lesson.error) = (true, None);
    let key = key.to_string();
    app.call("bot_undo_learned", args, move |app, reply, _| {
        let lesson = self::lesson(app, &key);
        lesson.busy = false;
        lesson.error = reply.is_err().then(|| failed(reply));
    });
}

/// One file a turn changed in the bot's instructions, skills or memory.
pub fn learned(app: &App, key: &str, session: &str, commit: &str, file: &LearnedFile, undone: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let held = app.part::<State>().and_then(|s| s.lessons.get(key));
    let open = held.is_some_and(|l| l.open);
    let args = json!({ "sessionId": session, "commit": commit, "path": file.path });
    let summary = kit::swept(text(file.summary.clone()))
        .cursor(Cursor::Pointer)
        .font(type_::UI)
        .color(fade(c.foreground, 0.8))
        .group_color(c.foreground)
        .group_motion(kit::TRANSITION, kit::TRANSITION)
        .truncate()
        .shrink();
    let summary = if undone {
        summary
            .text_decorations([TextDecoration::strikethrough(0..file.summary.len())])
            .layer_opacity(0.6)
    } else {
        summary
    };
    let kind = kit::swept(text(lesson_kind(file))).cursor(Cursor::Pointer);
    let kind = kind.font(type_::UI).color(c.muted_foreground);
    let (of, asks) = (key.to_string(), args.clone());
    let head = row()
        .key("head")
        .role("button")
        .label(format!("{} {}", lesson_kind(file), file.summary))
        .expanded(open)
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .click_slop(kit::STRAY)
        .max_w_full()
        .gap(8.0)
        .items_center()
        .child(kind.shrink_by(0.0))
        .child(summary)
        .on_press(move |app: &mut App, _: &mut Tx| toggle(app, &of, asks.clone()));
    let diff = held.filter(|l| l.open).and_then(|l| Some((l, l.diff.as_ref()?)));
    let below = diff.map(|(lesson, sides)| {
        let changed = sides.old.as_deref() != Some(&*sides.new);
        let diff = changed.then(|| {
            let of = key.to_string();
            let press = move |app: &mut App, press, _: &mut Tx| self::lesson(app, &of).lines.press(press);
            let id = format!("diff:{}", key.replace('/', ":"));
            let code = CodeLook::new(look, app.prefs.str(CODE_THEME_KEY));
            let diff = diff_view(id, &code, sides, &lesson.lines).on_press(press).build();
            col()
                .key("diff")
                .w_full()
                .radius(radius::LG)
                .border(1.0, fade(c.border, 0.6))
                .border_layout()
                .clip_rounded(radius::LG)
                .child(diff)
        });
        let foot = if undone {
            text("Undone")
                .font(SMALL)
                .color(fade(c.muted_foreground, 0.7))
                .selectable(true)
        } else {
            let (of, asks) = (key.to_string(), args.clone());
            Button::new("undo")
                .label("Undo")
                .icon_start(&lucide::UNDO2)
                .variant(Variant::Ghost)
                .size(Size::Xs)
                .muted()
                .disabled(lesson.busy)
                .build(look)
                .ml(-8.0)
                .on_press(move |app: &mut App, _: &mut Tx| undo(app, &of, asks.clone()))
        };
        diff.into_iter().chain([foot])
    });
    let error = held.and_then(|l| l.error.clone()).map(|e| {
        let e = text(e).font(SMALL).color(c.destructive);
        e.wrap_anywhere().selectable(true)
    });
    col()
        .key(key.replace('/', ":"))
        .w_full()
        .items_start()
        .gap(8.0)
        .child(kit::focus_ring(look, head))
        .children(below.into_iter().flatten())
        .children(error)
}
