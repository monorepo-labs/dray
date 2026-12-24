//! What an open row shows under itself.

use rune::{El, ScrollSpec, TextStyle, Tx, col, icon, row, text};
use ui_base::dray_core::events::FileEdit;
use ui_base::icons::lucide;
use ui_base::kit::Look;
use ui_base::theme::{ScrollBar, fade};
use ui_base::{App, radius, type_};
use ui_code::{CODE_THEME_KEY, CodeLook, code_view, diff_view};

use crate::State;
use crate::call::Body;

const MONO: TextStyle = type_::CHAT.mono();
const OUTPUT: TextStyle = type_::TOOL.mono();
/// `max-h-96`.
const TALLEST: f32 = 384.0;

/// `whitespace-pre-wrap`, and a word too long for a line broken: React scrolls
/// to it instead, which nobody finds.
fn prose(words: impl rune::IntoTextStr, font: TextStyle, ink: rune::Color) -> El {
    text(words)
        .font(font)
        .color(ink)
        .wrap_anywhere()
        .shrink()
        .selectable(true)
}

/// Scrolls once it is taller than `max-h-96`.
fn capped(look: &Look, key: &str, inside: El) -> El {
    col()
        .key(key)
        .w_full()
        .max_h(TALLEST)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(inside)
        .scroll_bar_styled(look.scroll_bar())
}

fn boxed(look: &Look, inside: El) -> El {
    col()
        .w_full()
        .radius(radius::MD)
        .fill(look.c.raised)
        .clip_rounded(radius::MD)
        .child(inside)
}

/// A box whose lines keep their own ends, and scroll sideways past its edge.
fn wide(look: &Look, key: &str, lines: El) -> El {
    let lines = col().px(10.0).py(8.0).child(lines.selectable(true));
    let scroller = row().key(key).w_full().scroll_x().child(lines);
    boxed(look, scroller.scroll_bar_styled(look.scroll_bar().horizontal()))
}

pub fn code(app: &App) -> CodeLook<'_> {
    CodeLook::new(app.look(), app.prefs.str(CODE_THEME_KEY))
}

/// Scripts read a `/` in a key as a path.
fn id(key: &str, what: &str) -> String {
    format!("{what}:{}", key.replace('/', ":"))
}

pub fn draw(app: &App, key: &str, body: &Body) -> Option<El> {
    let look = app.look();
    let c = &look.c;
    let state = app.part::<State>()?;
    let padded = |words: &String| {
        col()
            .px(10.0)
            .py(8.0)
            .child(prose(words.as_str(), OUTPUT, c.muted_foreground))
    };
    Some(match body {
        Body::Diff(sides) => {
            let of = key.to_string();
            diff_view(id(key, "diff"), &code(app), sides, state.opened(key))
                .on_press(move |app: &mut App, press, _| app.part_mut::<State>().press(&of, press))
                .build()
        }
        Body::Code(range) => {
            let of = key.to_string();
            let press = move |app: &mut App, press, _: &mut Tx| app.part_mut::<State>().press(&of, press);
            code_view(id(key, "code"), &code(app), range, state.opened(key), press)
        }
        Body::Edits(edits) => file_edits(app, key, edits)?,
        Body::Prose(words) => prose(words.as_str(), type_::CHAT, fade(c.foreground, 0.9)),
        Body::Command(words) => boxed(look, capped(look, "command", padded(words))),
        Body::Output(words) => boxed(look, capped(look, "output", padded(words))),
        Body::Fields(words) => wide(
            look,
            "fields",
            text(words.as_str()).font(OUTPUT).color(c.muted_foreground),
        ),
        Body::Error(words) => {
            let words = prose(format!("Error: {words}"), MONO, fade(c.foreground, 0.9));
            capped(look, "error", words)
        }
        Body::Answer(words) => capped(
            look,
            "answer",
            prose(words.as_str(), type_::CHAT, fade(c.foreground, 0.9)),
        ),
    })
}

/// The diffs a patch made. One has no header, since the row over it names the
/// file; of several, each opens on its own.
pub fn file_edits(app: &App, key: &str, edits: &[FileEdit]) -> Option<El> {
    let edits: Vec<_> = edits
        .iter()
        .map(|edit| ui_code::FileEdit {
            path: edit.path.clone(),
            change: format!("{:?}", edit.change),
            unified_diff: edit.unified_diff.clone().filter(|patch| !patch.is_empty()),
        })
        .collect();
    let of = key.to_string();
    let toggle = move |app: &mut App, edit: &str, _: &mut Tx| app.part_mut::<State>().toggle(&of, edit);
    ui_code::file_edits(app.look(), &edits, app.part::<State>()?.edits(key), toggle)
}

/// The pictures a call came back with, as words until the `pictures` job draws them.
pub fn pictures(look: &Look, count: usize) -> El {
    let c = look.c.muted_foreground;
    let one = |i: usize| {
        let word = text("image").font(type_::CHAT).color(c);
        let mark = icon(&lucide::IMAGE, 14.0).color(c);
        row().key(i.to_string()).gap(6.0).items_center().child(mark).child(word)
    };
    row().w_full().wrap().gap(6.0).children((0..count).map(one))
}
