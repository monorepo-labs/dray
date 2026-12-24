//! The lines a ranged read came back with, highlighted and numbered as they are
//! in the file (`CodeView.tsx`).

use std::cell::RefCell;

use rune::{El, GrowthSpec, ScrollSpec, Spring, col, growth::edge::NO_MASK, rich, row, text};
use rune_kit_core::syntax::SyntaxSession;
use ui_theme::{ScrollBar, Theme};

use crate::{FONT, ReadRange, diff, ground, plain, syntax};

/// `max-h-96`, or a read of 2,000 lines would push the chat off the screen.
const TALLEST: f32 = 384.0;
/// Over the first line and under the last.
const EDGE: f32 = 8.0;

/// The lines, and what each is coloured. Kept while they are on screen.
pub struct Lines {
    lines: Vec<String>,
    start: usize,
    /// Behind a cell since asking for a line's colours is what works them out.
    session: RefCell<SyntaxSession>,
}

impl Lines {
    pub fn new(range: &ReadRange) -> Lines {
        let body = range.text.strip_suffix('\n').unwrap_or(&range.text);
        let mut session = SyntaxSession::for_path(range.path, body);
        session.flush();
        Lines {
            lines: body.split('\n').map(Into::into).collect(),
            start: range.start as usize,
            session: RefCell::new(session),
        }
    }

    fn line(&self, look: &Theme, i: usize) -> El {
        let spans = self.session.borrow_mut().line_spans(i, &syntax(look), 0);
        let digits = (self.start + self.lines.len()).saturating_sub(1).max(1).ilog10() as f32 + 1.0;
        let ch = rune::text::measure("0", &[], FONT, None).0;
        let number = text((self.start + i).to_string())
            .font(FONT)
            .color(diff::number(look))
            .a11y_hidden();
        let gutter = row().w((digits + 3.0) * ch).pr(ch).justify_end().child(number);
        let code = rich(self.lines[i].clone(), spans.map(|(_, spans)| spans).unwrap_or_default())
            .font(FONT)
            .color(plain(look))
            .wrap_anywhere()
            .selectable(true);
        row()
            .w_full()
            .items_start()
            .child(gutter)
            .child(col().grow(1.0).min_w(0.0).px(ch).child(code))
    }

    /// The box they are drawn in. `get` finds them again as the reader scrolls.
    pub fn view<S: 'static>(&self, look: &Theme, get: impl Fn(&S) -> Option<(&Lines, &Theme)> + 'static) -> El {
        let still = GrowthSpec {
            spring: Spring::NONE,
            edge: NO_MASK,
        };
        let list = col().key("lines").w_full().growth(still).virtual_rows(
            self.lines.len(),
            FONT.line_height,
            |_: &S, i| i.to_string().into(),
            move |s: &S, i| get(s).map_or_else(rune::el, |(lines, look)| lines.line(look, i)),
        );
        col()
            .key("code")
            .w_full()
            .max_h(TALLEST)
            .py(EDGE)
            .fill(ground(look))
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list)
            .scroll_bar_styled(look.scroll_bar())
    }
}
