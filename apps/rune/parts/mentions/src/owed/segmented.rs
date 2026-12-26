//! For `ui-kit` (`Segmented.tsx`): equal segments on a pill, the thumb sliding
//! between them. The kit's own is `ui/segmented.tsx`, which is squarer.

use rune::{Cursor, Curve, Easing, El, el, row};
use ui_base::kit::shadows;
use ui_base::theme::Theme;

/// Half of any segment's height or more: a pill.
const PILL: f32 = 999.0;
const SLIDE: Curve = Curve::tween(0.2, Easing::cubic(0.0, 0.0, 0.2, 1.0));

/// Each option's name and what it draws. `pick` wires its press.
pub fn segmented(
    look: &Theme,
    key: &str,
    label: &str,
    options: Vec<(String, El)>,
    at: usize,
    pick: impl Fn(usize, El) -> El,
) -> El {
    let c = &look.c;
    let n = options.len();
    let segment = |(i, (name, content)): (usize, (String, El))| {
        let on = i == at;
        let thumb = || {
            shadows(el(), look.shadow("--shadow-button"))
                .key(format!("{key}/thumb"))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radius(PILL)
                .fill(c.thumb)
                .animated_changes()
                .instant_entrances()
                .matched(format!("{key}/thumb"))
                .matched_in_place()
                .matched_motion(SLIDE)
        };
        let cell = row()
            .key(format!("{key}/{i}"))
            .role("button")
            .label(name)
            .a11y_selected(on)
            .focusable(false)
            .preserve_focus_on_press(true)
            .cursor(Cursor::Pointer)
            .px(8.0)
            .py(4.0)
            .center()
            .radius(PILL)
            .hover_group()
            .children(on.then(thumb))
            .child(
                // A plugin's initial takes the room of the mark it stands for.
                row().min_w(14.0).center().child(
                    content
                        .color(if on { c.foreground } else { c.muted_foreground })
                        .group_color(c.foreground),
                ),
            );
        pick(i, cell)
    };
    row()
        .key(key)
        .role("group")
        .label(label)
        .padding(2.0)
        .radius(PILL)
        .fill(c.well)
        .child(
            row()
                .equal_columns(n)
                .children(options.into_iter().enumerate().map(segment)),
        )
}
