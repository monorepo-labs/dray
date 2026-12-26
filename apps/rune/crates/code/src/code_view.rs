//! What a ranged read returned (`components/chat/CodeView.tsx`): not a diff, so
//! one column of code, numbered from where the range starts.

use std::rc::Rc;

use rune::{El, ScrollSpec, Tx, col, memo};
use ui_theme::{SCROLL_BAR, ScrollBar};

use crate::held::{self, Code, Key};
use crate::lines::{CodeLine, Lines, OnPress, Press, ch, digits, fixed, frame, grouped};
use crate::look::{CodeLook, READ_FONT};
use crate::rows::{Kind, Line, Opened};
use crate::sides::ReadRange;

/// A longer read scrolls inside its frame (`max-h-96`).
const TALLEST: f32 = 384.0;
/// Over the first line and under the last.
const PAD: f32 = 8.0;

/// The lines `range` holds, in a frame that scrolls past [`TALLEST`]. `opened`
/// is which long lines are shown whole, and `press` gets the next one pressed.
pub fn code_view<S: 'static>(
    key: impl Into<String>,
    look: &CodeLook,
    range: &ReadRange,
    opened: &Opened,
    press: impl Fn(&mut S, Press, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let code = held::code(range);
    // Long lines wrap, so this is the least it stands.
    let tall = code.text.len() as f32 * READ_FONT.line_height + 2.0 * PAD > TALLEST - 2.0;
    let named = Key::range(range);
    let of = named.content();
    let version = (
        (named, code.coloured, range.start_line, opened.version()),
        (look.version(), rune::text::font_epoch()),
    );
    let press: OnPress<S> = Rc::new(press);
    let lines = memo(format!("{key}-lines"), version, || {
        lines(look, range, opened, &code, of, press)
    });
    // The ground stops short of the frame's line and the bar, which stand on the page.
    let ground = col().w_full().fill(look.ground()).child(lines);
    let ground = col().w_full().child(ground);
    frame(look)
        .key(key)
        .max_h(TALLEST)
        .scroll(ScrollSpec::default())
        .child(ground.pr(if tall { SCROLL_BAR } else { 0.0 }))
        .scroll_bar_styled(look.app.scroll_bar())
}

fn lines<S: 'static>(
    look: &CodeLook,
    range: &ReadRange,
    opened: &Opened,
    code: &Code,
    of: u64,
    press: OnPress<S>,
) -> El {
    let count = code.text.len();
    let last = range.start_line.max(1) + count as i64 - 1;
    let lines = Lines {
        look: look.inks,
        wrap: true,
        font: READ_FONT,
        ch: ch(READ_FONT),
        fixed: fixed(READ_FONT),
        digits: digits(count).max(digits(last.max(1) as usize)),
        rule: 2.0,
        press: Some(press),
        of,
    };
    let rows = (0..count).map(|at| {
        let line = Line {
            kind: Kind::Same,
            old: None,
            new: Some(at),
            partner: None,
        };
        let line = CodeLine {
            text: &code.text,
            paint: &code.paint,
            at,
            line,
            from: range.start_line.max(1),
            marks: &[],
            whole: opened.shows(line, of),
        };
        lines.line(&line).key(at.to_string())
    });
    col()
        .w_full()
        .py(PAD)
        .selection_group(true)
        .children(grouped(rows.collect()).map(|group| group.w_full()))
}
