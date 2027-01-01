//! What a turn taught the bot, one lesson a line (`LearnedLine`): it opens to
//! its diff, with Undo under that.

use rune::{Cursor, El, TextDecoration, TextStyle, Tx, col, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{self, Button, Size, Variant};
use ui_base::theme::fade;
use ui_base::{App, Reply, Value, json, opens, radius, type_};
use ui_code::{CODE_THEME_KEY, CodeLook, Opened, Sides, diff_view};

use crate::State;
use crate::items::{Item, lesson_kind, run_kind};
use crate::run;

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

pub fn toggle(app: &mut App, key: &str, args: Value, tx: &mut Tx) {
    opens(app, tx);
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
    app.call("bot_learned_diff", args, move |app, reply, tx| {
        opens(app, tx);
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

/// A line that opens: a grey word, then what it says.
fn head(app: &App, word: &str, says: El, label: String, open: bool, press: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let look = app.look();
    let word = kit::swept(text(word.to_string())).cursor(Cursor::Pointer);
    let word = word.font(type_::UI).color(look.c.muted_foreground);
    let e = row()
        .key("head")
        .role("button")
        .label(label)
        .expanded(open)
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .click_slop(kit::STRAY)
        .max_w_full()
        .gap(8.0)
        .items_center()
        .child(word.shrink_by(0.0))
        .child(says)
        .on_press(move |app: &mut App, tx: &mut Tx| press(app, tx));
    kit::focus_ring(look, e)
}

/// The words beside a head's grey one.
fn says(app: &App, words: String) -> El {
    let c = &app.look().c;
    kit::swept(text(words))
        .cursor(Cursor::Pointer)
        .font(type_::UI)
        .color(fade(c.foreground, 0.8))
        .group_color(c.foreground)
        .group_motion(kit::TRANSITION, kit::TRANSITION)
        .truncate()
        .shrink()
}

/// A run of things learned, folded to one line that says how many.
pub fn learned_run(app: &App, key: &str, items: &[Item]) -> El {
    let open = run::is_open(app, key);
    let (word, count) = (run_kind(items), format!("{} updates", items.len()));
    let (label, of) = (format!("{word} {count}"), key.to_string());
    let press = move |app: &mut App, tx: &mut Tx| run::toggle(app, &of, tx);
    let head = head(app, word, says(app, count), label, open, press);
    if !open {
        return head;
    }
    run::opened(app, head, items.iter().filter_map(|item| learned(app, item, false)))
}

/// One file a turn changed in the bot's instructions, skills or memory. `alone`
/// where it is a row of its own rather than one of a run.
pub fn learned(app: &App, item: &Item, alone: bool) -> Option<El> {
    let Item::Learned {
        key,
        session,
        commit,
        file,
        undone,
        ..
    } = item
    else {
        return None;
    };
    let look = app.look();
    let c = &look.c;
    let held = app.part::<State>().and_then(|s| s.lessons.get(key));
    let open = held.is_some_and(|l| l.open);
    let args = json!({ "sessionId": session, "commit": commit, "path": file.path });
    let mut summary = says(app, file.summary.clone());
    if *undone {
        summary = summary
            .text_decorations([TextDecoration::strikethrough(0..file.summary.len())])
            .layer_opacity(0.6);
    }
    let kind = lesson_kind(file);
    let label = format!("{kind} {}", file.summary);
    let (of, asks) = (key.to_string(), args.clone());
    let head = head(app, &kind, summary, label, open, move |app, tx| {
        // The next lesson to land folds this one into a run, which has to open
        // on what the reader is reading.
        if alone {
            run::set_open(app, &of, !open);
        }
        toggle(app, &of, asks.clone(), tx);
    });
    let diff = held.filter(|l| l.open).and_then(|l| Some((l, l.diff.as_ref()?)));
    let below = diff.map(|(lesson, sides)| {
        let changed = sides.old.as_deref() != Some(&*sides.new);
        let diff = changed.then(|| {
            let of = key.to_string();
            let press = move |app: &mut App, press, tx: &mut Tx| {
                self::lesson(app, &of).lines.press(press);
                opens(app, tx);
            };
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
        let foot = if *undone {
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
    let e = col().key(key.replace('/', ":")).w_full().items_start().gap(8.0);
    Some(e.child(head).children(below.into_iter().flatten()).children(error))
}
