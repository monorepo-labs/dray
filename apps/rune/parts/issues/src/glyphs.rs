//! What a row draws that `ui-issues` leaves to it: pills and people.

use dray_core::issues::IssuePerson;
use rune::{Color, El, row};
use ui_base::theme::Theme;
use ui_base::{dray_core, faces};

/// A bordered pill: a project, a pull request, a task.
pub fn chip(edge: Color) -> El {
    row()
        .shrink_by(0.0)
        .items_center()
        .gap(4.0)
        .px(7.0)
        .py(2.0)
        .radius(999.0)
        .border(1.0, edge)
}

/// Someone's picture, over their initial until it loads.
pub fn person(look: &Theme, who: &IssuePerson, size: f32) -> El {
    faces::person_photo(look, &who.name, size, who.avatar.as_deref())
        .shrink_by(0.0)
        .a11y_hidden()
}
