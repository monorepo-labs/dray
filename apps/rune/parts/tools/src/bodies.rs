//! What an open row shows under itself.

use rune::{Cursor, El, ScrollSpec, Span, TextStyle, col, icon, rich, row, text};
use ui_base::dray_core::events::FileEdit;
use ui_base::icons::lucide;
use ui_base::kit::{self, Look, fold_chevron};
use ui_base::theme::{ScrollBar, fade};
use ui_base::turns::tools::shorten_path;
use ui_base::{App, radius, type_};
use ui_code::diff::{self, DiffView};

use crate::call::Body;
use crate::{GAP, State};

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

/// The hairline frame round code.
fn framed(look: &Look, inside: El) -> El {
    col()
        .w_full()
        .radius(radius::MD)
        .border(1.0, fade(look.c.border, 0.6))
        .clip_rounded(radius::MD)
        .child(inside)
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
        Body::Diff => {
            state.diffs.get(key)?;
            let (get, get_mut) = (key.to_string(), key.to_string());
            let view = DiffView::new(
                move |app: &App| app.part::<State>().expect("made in init").diff(&get),
                move |app: &mut App| app.part_mut::<State>().diff_mut(&get_mut),
            )
            .key("diff")
            .whole(true);
            let name = format!("diff:{}", key.replace('/', ":"));
            let view = diff::drawn(diff::dressed(view, look), &name, app, look);
            // `@pierre/diffs` leaves 8px over the first line and under the last.
            framed(look, col().w_full().py(8.0).fill(ui_code::ground(look)).child(view))
        }
        Body::Code => {
            let lines = state.codes.get(key)?;
            let of = key.to_string();
            let view = lines.view(look, move |app: &App| {
                Some((app.part::<State>()?.codes.get(&of)?, app.look()))
            });
            framed(look, view)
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

/// The colour of one line of a unified diff. The headers first: `---` and `+++`
/// would read as lines.
fn ink(look: &Look, line: &str) -> rune::Color {
    let c = &look.c;
    match line {
        l if l.starts_with("@@") => look.var("--accent-thinking"),
        l if l.starts_with("+++") || l.starts_with("---") => fade(c.muted_foreground, 0.6),
        l if l.starts_with('+') => c.accent_add,
        l if l.starts_with('-') => c.destructive,
        _ => c.muted_foreground,
    }
}

fn unified(look: &Look, patch: &str) -> El {
    let mut at = 0;
    let spans = patch.split('\n').map(|line| {
        let from = at;
        at += line.len() + 1;
        Span::new(from, from + line.len()).color(ink(look, line))
    });
    let spans: Vec<Span> = spans.filter(|s| s.start < s.end).collect();
    wide(look, "patch", rich(patch.to_string(), spans).font(OUTPUT))
}

/// The diffs a patch made (`FileEdits.tsx`). One has no header, since the row
/// over it names the file; of several, each opens on its own.
pub fn file_edits(app: &App, key: &str, edits: &[FileEdit]) -> Option<El> {
    let look = app.look();
    let patch = |edit: &FileEdit| edit.unified_diff.clone().filter(|p| !p.is_empty());
    if let [edit] = edits {
        return patch(edit).map(|p| unified(look, &p));
    }
    let one = |edit: &FileEdit| {
        let of = format!("{key}/edit/{}-{:?}", edit.path, edit.change);
        let open = app.part::<State>().is_some_and(|s| s.is_open(&of, false));
        let (patch, name) = (patch(edit), shorten_path(&edit.path));
        let words = text(name.clone())
            .font(MONO)
            .color(fade(look.c.foreground, 0.8))
            .truncate()
            .shrink()
            .help(edit.path.clone());
        let head = row().key("head").w_full().gap(8.0).items_center().child(words);
        let head = if patch.is_some() {
            let of = of.clone();
            let head = head
                .role("button")
                .label(name)
                .expanded(open)
                .cursor(Cursor::Default)
                .child(fold_chevron(look, open))
                .on_press(move |app: &mut App| app.part_mut::<State>().set_open(&of, !open));
            kit::focus_ring(look, head)
        } else {
            head
        };
        let body = patch.filter(|_| open).map(|p| unified(look, &p));
        col()
            .key(of.replace('/', ":"))
            .w_full()
            .gap(GAP)
            .hover_group()
            .child(head)
            .children(body)
    };
    Some(col().w_full().gap(GAP).children(edits.iter().map(one)))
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
