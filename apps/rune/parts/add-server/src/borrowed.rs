//! Pieces `kit-controls` owns, drawn here until its are in: a segmented control
//! that takes a badge, and the copied mark.

use std::time::Duration;

use rune::{Color, Cursor, El, Tx, el, row};
use ui_base::icons::lucide;
use ui_base::kit::{Look, shadows};
use ui_base::{App, fade};

use crate::{State, state};

/// `useCopied`: how long a copy button wears its check mark.
const COPIED: Duration = Duration::from_millis(1600);

/// Puts `text` on the clipboard and marks the button `key` as having done it.
/// A failed write is logged and marks nothing.
pub fn copy(tx: &mut Tx, key: String, text: &str) {
    tx.copy_then(text, move |app: &mut App, wrote, _| {
        if let Err(e) = wrote {
            return log::warn!("could not copy: {e:?}");
        }
        let state = app.part_mut::<State>();
        state.copies += 1;
        let copy = state.copies;
        state.copied.insert(key.clone(), copy);
        let Some(handle) = app.handle() else { return };
        std::thread::spawn(move || {
            std::thread::sleep(COPIED);
            handle.update(move |app: &mut App, _| {
                let copied = &mut app.part_mut::<State>().copied;
                // Copied again meanwhile: that press holds the mark now.
                if copied.get(&key) == Some(&copy) {
                    copied.remove(&key);
                }
            });
        });
    });
}

/// The copy glyph, or its check mark just after a press.
pub fn copy_icon(app: &App, key: &str) -> &'static rune::Icon {
    if state(app).is_some_and(|s| s.copied.contains_key(key)) {
        &lucide::CHECK
    } else {
        &lucide::COPY
    }
}

/// `Segmented.tsx`: a pick on a round track, its thumb sliding between equal
/// segments. `options` are what a screen reader hears and what is drawn.
pub fn segmented(
    look: &Look,
    key: &str,
    name: &str,
    options: Vec<(String, El)>,
    at: usize,
    pick: impl Fn(&mut App, usize) + Clone + 'static,
) -> El {
    let c = &look.c;
    let round = 999.0;
    let count = options.len();
    let segments = options.into_iter().enumerate().map(|(i, (label, content))| {
        let on = i == at;
        let thumb = shadows(el(), look.shadow("--shadow-button"))
            .key(format!("{key}/thumb"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .radius(round)
            .fill(c.thumb)
            .matched_in_place();
        let pick = pick.clone();
        row()
            .key(format!("{key}/{i}"))
            .role("button")
            .label(label)
            .checked(on)
            .px(8.0)
            .py(4.0)
            .center()
            .radius(round)
            .cursor(Cursor::Pointer)
            .hover_group()
            .children(on.then_some(thumb))
            .child(content)
            // The caret stays in the field, so the reader types on after picking.
            .preserve_focus_on_press(true)
            .on_press(move |app: &mut App| pick(app, i))
    });
    el().key(key)
        .role("group")
        .label(name)
        .equal_columns(count)
        .padding(2.0)
        .radius(round)
        .fill(c.well)
        .children(segments)
}

/// A muted ink that takes the page's on hover, as most quiet text here does.
pub fn quiet(look: &Look, e: El) -> El {
    e.color(look.c.muted_foreground).group_color(look.c.foreground)
}

/// The rule a link gets under the pointer, 2px under its baseline.
pub fn hover_rule(ink: Color) -> El {
    el().pin(Some(0.0), None, Some(0.0), Some(1.0))
        .h(1.0)
        .fill(fade(ink, 1.0))
        .group_opacity(0.0, 1.0)
        .a11y_hidden()
}
