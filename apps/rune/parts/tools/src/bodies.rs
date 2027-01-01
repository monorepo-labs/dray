//! What an open row shows under itself.

use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use ui_base::dray_core::events::FileEdit;
use ui_base::kit::Look;
use ui_base::theme::{SCROLL_BAR, ScrollBar, fade};
use ui_base::{App, opens, radius, type_};
use ui_code::{CODE_THEME_KEY, CodeLook, Press, code_view, diff_view};

use crate::State;
use crate::call::Body;

pub const MONO: TextStyle = type_::CHAT.mono();
const OUTPUT: TextStyle = type_::TOOL.mono();
/// `max-h-96`.
const TALLEST: f32 = 384.0;
/// `px-2.5 py-2`.
const PAD: (f32, f32) = (10.0, 8.0);

/// `whitespace-pre-wrap`, and a word too long for a line broken.
fn prose(words: impl rune::IntoTextStr, font: TextStyle, ink: rune::Color) -> El {
    text(words)
        .font(font)
        .color(ink)
        .wrap_anywhere()
        .shrink()
        .selectable(true)
}

/// `words` in a box that scrolls once it is taller than `max-h-96`, and sideways
/// to the end of a word too long for its lines. `of` is its row and its name there.
fn capped(app: &App, of: (&str, &str), words: &str, (font, ink): (TextStyle, Color), pad: (f32, f32)) -> El {
    let longest = words.split_whitespace().max_by_key(|word| word.chars().count());
    let reach = longest.map_or(0.0, |word| rune::text::measure(word, &[], font, Some(1.0)).0);
    let reach = reach + 2.0 * pad.0;
    let own = format!("{}/{}", of.0, of.1);
    let short = app.part::<State>().and_then(|s| s.short.get(&own)).copied();
    let bar = app.look().scroll_bar();
    let scroller = col().key(of.1).w_full().max_h(TALLEST).scroll(ScrollSpec::default());
    let scroller = match short {
        // What scrolls sideways is as wide as it likes, so its lines are told where to end.
        Some(room) => scroller
            .scroll_xy()
            .child(
                col()
                    .w(room)
                    .px(pad.0)
                    .pt(pad.1)
                    .pb(pad.1 + SCROLL_BAR)
                    .child(text(words).font(font).color(ink).wrap().selectable(true)),
            )
            .child(el().w(reach))
            .scroll_bars_xy_styled(bar, bar.horizontal()),
        None => scroller
            .child(col().w_full().px(pad.0).py(pad.1).child(prose(words, font, ink)))
            .scroll_bar_styled(bar),
    };
    let laid_out = move |app: &mut App, [_, _, wide, _]: [f32; 4], tx: &mut Tx| {
        if !app.part_mut::<State>().fit(&own, (reach > wide).then_some(wide)) {
            tx.live_only();
        }
    };
    col().w_full().on_layout_tx(laid_out).child(scroller)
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
    let lines = col().px(PAD.0).py(PAD.1).child(lines.selectable(true));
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

/// Opens a fold or a long line in row `key`'s code.
fn press(app: &mut App, key: &str, press: Press, tx: &mut Tx) {
    app.part_mut::<State>().press(key, press);
    opens(app, tx);
}

pub fn draw(app: &App, key: &str, body: &Body) -> Option<El> {
    let look = app.look();
    let c = &look.c;
    let state = app.part::<State>()?;
    let output = (OUTPUT, c.muted_foreground);
    let said = fade(c.foreground, 0.9);
    Some(match body {
        Body::Diff(sides) => {
            let of = key.to_string();
            diff_view(id(key, "diff"), &code(app), sides, state.opened(key))
                .on_press(move |app: &mut App, line, tx| press(app, &of, line, tx))
                .build()
        }
        Body::Code(range) => {
            let of = key.to_string();
            let press = move |app: &mut App, line, tx: &mut Tx| press(app, &of, line, tx);
            code_view(id(key, "code"), &code(app), range, state.opened(key), press)
        }
        Body::Edits(edits) => file_edits(app, key, edits)?,
        Body::Prose(words) => prose(words.as_str(), type_::CHAT, said),
        Body::Command(words) => boxed(look, capped(app, (key, "command"), words, output, PAD)),
        Body::Output(words) => boxed(look, capped(app, (key, "output"), words, output, PAD)),
        Body::Fields(words) => wide(
            look,
            "fields",
            text(words.as_str()).font(OUTPUT).color(c.muted_foreground),
        ),
        Body::Error(words) => capped(
            app,
            (key, "error"),
            &format!("Error: {words}"),
            (MONO, said),
            (0.0, 0.0),
        ),
        Body::Answer(words) => capped(app, (key, "answer"), words, (type_::CHAT, said), (0.0, 0.0)),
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
    let toggle = move |app: &mut App, edit: &str, tx: &mut Tx| {
        app.part_mut::<State>().toggle(&of, edit);
        opens(app, tx);
    };
    ui_code::file_edits(app.look(), &edits, app.part::<State>()?.edits(key), toggle)
}
