use dray_core::issues::IssueTracker;
use rune::{El, el, row, text};
use ui_theme::type_;

use crate::{Ink, art, dray, named};

/// A tracker's mark (`TrackerIcon.tsx`): the built-in ones' own, a plugin's
/// `picture`, else the first letter of the plugin's `name`, or of its id where
/// it is no longer installed.
pub fn tracker_icon(
    tracker: IssueTracker,
    name: Option<&str>,
    picture: Option<&str>,
    size: f32,
    ink: impl Into<Ink>,
) -> El {
    let ink = ink.into();
    let id = match tracker {
        IssueTracker::Linear => return named(&dray::LINEAR, size, ink, "Linear"),
        IssueTracker::Github => return named(&dray::GIT_HUB, size, ink, "GitHub"),
        IssueTracker::Gitlab => return named(&dray::GIT_LAB, size, ink, "GitLab"),
        IssueTracker::Plugin(id) => id,
    };
    match picture.filter(|url| !url.is_empty()) {
        Some(url) => art(url).map_or_else(|| el().size(size, size).shrink_by(0.0), |art| art.el(size)),
        None => {
            let letter: String = name
                .unwrap_or(id)
                .chars()
                .take(1)
                .flat_map(char::to_uppercase)
                .collect();
            row()
                .size(size, size)
                .center()
                .shrink_by(0.0)
                .child(ink.on(text(letter).font(type_::medium(type_::XS))))
        }
    }
    .a11y_hidden()
}
