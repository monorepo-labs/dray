//! The small pieces both screens draw.

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, ScrollSpec, Span, TextStyle, Tx, col, rich, row, text};
use ui_base::kit::divider;
use ui_base::theme::Theme;
use ui_base::{App, type_};
use ui_prs::counts;

/// Text in several inks on one line.
pub fn inks(parts: &[(&str, rune::Color)], font: TextStyle) -> El {
    let mut all = String::new();
    let mut spans = Vec::new();
    for (words, ink) in parts {
        let from = all.len();
        all.push_str(words);
        spans.push(Span::new(from, all.len()).color(*ink));
    }
    rich(all, spans).font(font)
}

/// Its counts, or that it has none.
pub fn size(look: &Theme, file: &crate::data::ChangedFile) -> El {
    if file.binary {
        text("binary").font(type_::UI).color(look.c.muted_foreground)
    } else {
        counts(look, file.added, file.removed)
    }
}

/// `Note.tsx`: one line where a diff would be.
pub fn note(look: &Theme, words: impl Into<String>, error: bool) -> El {
    let c = &look.c;
    row().w_full().px(12.0).py(8.0).child(
        text(words.into())
            .font(type_::UI)
            .color(if error { c.destructive } else { c.muted_foreground })
            .wrap()
            .min_w(0.0)
            .shrink(),
    )
}

/// One sentence in the middle of whatever room there is.
pub fn centred(look: &Theme, words: impl Into<String>, error: bool, pad: f32) -> El {
    let c = &look.c;
    row().w_full().h_full().min_h(0.0).center().padding(pad).child(
        text(words.into())
            .font(type_::UI)
            .color(if error { c.destructive } else { c.muted_foreground })
            .align(rune::Align::Center)
            .wrap()
            .shrink(),
    )
}

/// A column under a rule of its own, as `border-b` draws it.
pub fn ruled(look: &Theme, e: El) -> El {
    col().w_full().shrink_by(0.0).child(e).child(divider(look))
}

/// `content` in a list that scrolls, back where `at` says the reader left it.
/// React hides a screen and its scroll with it; here one that is left is gone.
pub fn scroller(look: &Theme, key: String, at: Option<&Rc<Cell<f32>>>, content: impl IntoIterator<Item = El>) -> El {
    let at = at.cloned().unwrap_or_default();
    let (y, named) = (at.get(), key.clone());
    // Rune runs this the first time it meets the handler and not the element, so
    // it is always here: one added once the list had moved would cut that scroll.
    let back = move |_: &mut App, tx: &mut Tx| {
        if y > 0.0 {
            tx.scroll_to_instant(named.clone(), 0.0, y);
        }
    };
    let list = col()
        .on_mount(back)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |to| at.set(to.offset[1]))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .children(content);
    look.scroll_box(key, list)
}
