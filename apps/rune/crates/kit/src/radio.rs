use rune::{Cursor, El, row, text};
use ui_theme::{radius, type_};

use crate::{Look, SHADOW_2XS, focus_ring, shadows};

/// `SegmentedRadio` in SettingsPage.tsx: a recessed rail with the picked
/// segment raised on it. Unlike [`crate::segmented`] each is as wide as its
/// word, and nothing slides. `pick` wires a segment's press; the arrow keys,
/// Home and End press the one they land on.
pub fn segmented_radio(
    look: &Look,
    key: &str,
    name: &str,
    labels: &[&str],
    at: usize,
    pick: impl Fn(usize, El) -> El,
) -> El {
    let c = &look.c;
    let segment = |(i, label): (usize, &&str)| {
        let on = i == at;
        let word = text(*label).font(type_::UI);
        let cell = row()
            .key(format!("{key}/{i}"))
            .role("radio")
            .label(*label)
            .checked(on)
            .px(12.0)
            .py(4.0)
            .radius(radius::SM)
            .cursor(Cursor::Pointer)
            .hover_group();
        let cell = if on {
            shadows(cell, SHADOW_2XS).fill(c.card).child(word.color(c.foreground))
        } else {
            cell.child(word.color(c.muted_foreground).group_color(c.foreground))
        };
        pick(i, focus_ring(look, cell))
    };
    row()
        .key(key)
        .role("radiogroup")
        .label(name)
        .focus_group()
        .gap(2.0)
        .padding(2.0)
        .radius(radius::LG)
        .fill(c.muted)
        .children(labels.iter().enumerate().map(segment))
}
