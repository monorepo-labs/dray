//! The small pieces both screens draw.

use std::cell::Cell;
use std::rc::Rc;

use rune::{Cursor, El, Icon, ScrollSpec, Side, Span, TextStyle, Tx, col, icon, rich, row, text};
use ui_base::kit::{divider, focus_ring, shadows};
use ui_base::theme::Theme;
use ui_base::{App, icons::lucide, radius, type_};

const MONO: TextStyle = type_::UI.mono();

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

/// `Counts.tsx`: git's own figures, a zero left out. U+2212 matches the plus's
/// weight and width.
pub fn counts(look: &Theme, added: u32, removed: u32) -> El {
    let (plus, minus) = (format!("+{added}"), format!("−{removed}"));
    let mut parts = Vec::new();
    if added > 0 {
        parts.push((plus.as_str(), look.c.accent_add));
    }
    if added > 0 && removed > 0 {
        parts.push((" ", look.c.foreground));
    }
    if removed > 0 {
        parts.push((minus.as_str(), look.c.destructive));
    }
    inks(&parts, MONO).truncate().shrink_by(0.0)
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

/// The glyph of a file's type. `icons` has not brought the Material set over
/// yet, so every file wears the plain sheet.
pub fn file_icon(look: &Theme, _path: &str) -> El {
    icon(&lucide::FILE, 16.0).color(look.c.muted_foreground).shrink_by(0.0)
}

/// A column under a rule of its own, as `border-b` draws it.
pub fn ruled(look: &Theme, e: El) -> El {
    col().w_full().shrink_by(0.0).child(e).child(divider(look))
}

/// Lucide's at the 1.5 stroke these three ask for.
pub static COLUMNS: Icon = Icon::svg(
    "changes-columns-2",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"></rect><path d="M12 3v18"></path></svg>"##,
);
pub static ROWS: Icon = Icon::svg(
    "changes-rows-3",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"></rect><path d="M21 9H3"></path><path d="M21 15H3"></path></svg>"##,
);
pub static COMPARE: Icon = Icon::svg(
    "changes-git-compare",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="18" cy="18" r="3"></circle><circle cx="6" cy="6" r="3"></circle><path d="M13 6h3a2 2 0 0 1 2 2v7"></path><path d="M11 18H8a2 2 0 0 1-2-2V9"></path></svg>"##,
);

/// `IconToggle.tsx`: both choices side by side, the one in force raised out of the well.
pub fn icon_toggle(
    look: &Theme,
    key: &str,
    options: &[(&'static Icon, &'static str)],
    at: usize,
    pick: impl Fn(usize, El) -> El,
) -> El {
    let c = &look.c;
    let button = |(i, (glyph, label)): (usize, &(&'static Icon, &'static str))| {
        let on = i == at;
        let mut e = row()
            .key(format!("{key}/{i}"))
            .role("button")
            .label(*label)
            .a11y_selected(on)
            .padding(4.0)
            .radius(radius::SM)
            .cursor(Cursor::Pointer)
            .hover_group()
            .help(*label)
            .help_side(Side::Left);
        let glyph = icon(glyph, 14.0);
        e = if on {
            shadows(e.fill(c.thumb), look.shadow("--shadow-button")).child(glyph.color(c.foreground))
        } else {
            e.child(glyph.color(c.muted_foreground).group_color(c.foreground))
        };
        pick(i, focus_ring(look, e))
    };
    row()
        .key(key)
        .shrink_by(0.0)
        .items_center()
        .gap(2.0)
        .padding(2.0)
        .radius(radius::MD)
        .fill(c.well)
        .children(options.iter().enumerate().map(button))
}

/// A list that scrolls, back where `at` says the reader left it.
pub fn scroller(key: String, at: Option<&Rc<Cell<f32>>>) -> El {
    let at = at.cloned().unwrap_or_default();
    let list = back_to(col(), key.clone(), at.get());
    list.key(key)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |to| at.set(to.offset[1]))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
}

/// Scrolls what `key` names to `y` as `e` comes on screen. React hides a screen
/// and its scroll with it; here one that is left is gone.
pub fn back_to(e: El, key: String, y: f32) -> El {
    if y <= 0.0 {
        return e;
    }
    e.on_mount(move |_: &mut App, tx: &mut Tx| tx.scroll_to_instant(key.clone(), 0.0, y))
}
