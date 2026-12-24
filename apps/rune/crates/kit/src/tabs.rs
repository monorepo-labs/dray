use rune::{Cursor, El, Icon, el, icon, row, text};
use ui_theme::{radius, type_};

use crate::{Look, focus_ring, shadows};

/// `ui/tabs`: a pane's own tab, soft-filled while it is the one shown.
pub fn tab_button(look: &Look, key: impl rune::IntoMemoKey, label: &str, active: bool) -> El {
    let c = &look.c;
    let e = row()
        .key(key)
        .role("tab")
        .label(label)
        .a11y_selected(active)
        .px(8.0)
        .py(4.0)
        .gap(6.0)
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Pointer)
        .hover_group()
        .fill(if active {
            look.fill_soft()
        } else {
            rune::Color::TRANSPARENT
        });
    let label = text(label).font(type_::UI);
    let label = if active {
        label.color(c.foreground)
    } else {
        label.color(c.muted_foreground).group_color(c.foreground)
    };
    focus_ring(look, e.child(label))
}

/// `segmented.tsx`: equal segments on a pill, the thumb sliding between them.
/// `pick` wires each segment's own press.
pub fn segmented(look: &Look, key: &str, labels: &[&str], at: usize, pick: impl Fn(usize, El) -> El) -> El {
    let c = &look.c;
    let segment = |(i, label): (usize, &&str)| {
        let on = i == at;
        let thumb = shadows(el(), look.shadow("--shadow-surface"))
            .key(format!("{key}/thumb"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .radius(radius::MD)
            .fill(c.thumb)
            .matched_in_place();
        let cell = row()
            .key(format!("{key}/{i}"))
            .role("radio")
            .label(*label)
            .checked(on)
            .grow(1.0)
            .px(8.0)
            .py(4.0)
            .center()
            .radius(radius::MD)
            .cursor(Cursor::Pointer)
            .children(on.then_some(thumb))
            .child(
                text(*label)
                    .font(type_::UI)
                    .color(if on { c.foreground } else { c.muted_foreground }),
            );
        pick(i, cell)
    };
    row()
        .key(key)
        .role("radiogroup")
        .focus_group()
        .padding(2.0)
        .radius(radius::LG)
        .fill(c.well)
        .children(labels.iter().enumerate().map(segment))
}

/// `Segmented.tsx`: a round track of equal halves, for a row of pills. Each is
/// its spoken name and what it draws; `pick` wires its press.
pub fn pill_segmented(
    look: &Look,
    key: &str,
    name: &str,
    options: Vec<(String, El)>,
    at: usize,
    pick: impl Fn(usize, El) -> El,
) -> El {
    let c = &look.c;
    let segment = |(i, (label, content)): (usize, (String, El))| {
        let on = i == at;
        let thumb = shadows(el(), look.shadow("--shadow-button"))
            .key(format!("{key}/thumb"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .radius(radius::XXL)
            .fill(c.thumb)
            .matched_in_place();
        let cell = row()
            .key(format!("{key}/{i}"))
            .role("button")
            .label(label)
            .a11y_selected(on)
            .px(8.0)
            .py(4.0)
            .center()
            .radius(radius::XXL)
            .cursor(Cursor::Pointer)
            .hover_group()
            .children(on.then_some(thumb))
            .child(content);
        pick(i, focus_ring(look, cell))
    };
    row()
        .key(key)
        .role("group")
        .label(name)
        .equal_columns(options.len())
        .padding(2.0)
        .radius(radius::XXL)
        .fill(c.well)
        .children(options.into_iter().enumerate().map(segment))
}

/// `IconToggle.tsx`: glyphs side by side in a well, the chosen one raised.
/// `pick` wires each one's own press.
pub fn icon_toggle(
    look: &Look,
    key: &str,
    options: &[(&str, &'static Icon)],
    at: usize,
    pick: impl Fn(usize, El) -> El,
) -> El {
    let c = &look.c;
    let segment = |(i, (name, glyph)): (usize, &(&str, &'static Icon))| {
        let on = i == at;
        let cell = row()
            .key(format!("{key}/{i}"))
            .role("button")
            .label(*name)
            .checked(on)
            .padding(4.0)
            .radius(radius::SM)
            .hover_group();
        // `strokeWidth={1.5}`, off the glyphs' own 2.
        let glyph = icon(glyph, 14.0).icon_stroke_scale(0.75);
        let cell = if on {
            shadows(cell, look.shadow("--shadow-button"))
                .fill(c.thumb)
                .child(glyph.color(c.foreground))
        } else {
            cell.child(glyph.color(c.muted_foreground).group_color(c.foreground))
        };
        pick(i, focus_ring(look, cell))
    };
    row()
        .key(key)
        .gap(2.0)
        .padding(2.0)
        .items_center()
        .radius(radius::MD)
        .fill(c.well)
        .children(options.iter().enumerate().map(segment))
}
