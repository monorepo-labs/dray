//! One label, in the colour the tracker gave it (`components/IssueLabelChip.tsx`).

use dray_core::issues::IssueLabel;
use rune::{El, TextStyle, el, row, text};
use ui_base::theme::Theme;

use crate::color::ink;

/// The label as a pill, in the text size of the row it sits in. A label with no
/// colour takes `rest`, that row's own ink.
pub fn label_chip(look: &Theme, label: &IssueLabel, font: TextStyle, rest: rune::Color) -> El {
    let color = ink(&label.color, !look.dark);
    row()
        .radius(999.0)
        .border(1.0, color.unwrap_or(look.c.border))
        // The border's own point is inside the box here, and outside it in CSS.
        .px(7.0)
        .py(2.0)
        .child(text(&label.name).font(font).color(color.unwrap_or(rest)).nowrap())
}

/// The colour alone, for a row that already carries the name as text.
pub fn label_dot(look: &Theme, label: &IssueLabel) -> El {
    el().size(8.0, 8.0)
        .radius(4.0)
        .fill(ink(&label.color, !look.dark).unwrap_or(look.c.muted_foreground))
}
