use rune::{Color, Curve, Easing, El, Icon, el, icon, row, text};
use ui_theme::{fade, radius, type_};

use crate::{Look, field::fades, outline, shadows};

/// `rounded-full`: more than half of anything here.
const PILL: f32 = 999.0;

/// `TabButton.tsx`: one entry in a row where exactly one is on. Its text takes
/// 13px; a count or a keycap tooltip is the caller's to add.
pub fn tab_button(look: &Look, key: impl rune::IntoMemoKey, label: &str, active: bool) -> El {
    let soft = look.var("--fill-soft");
    let fill = match active {
        true if soft.a > 0.0 => soft,
        true => look.var("--sidebar-accent"),
        false => Color::TRANSPARENT,
    };
    let words = text(label).font(type_::UI);
    let words = if active {
        words.color(look.var("--sidebar-accent-foreground"))
    } else {
        fades(words.color(look.c.muted_foreground).group_color(look.c.foreground))
    };
    row()
        .key(key)
        .role("tab")
        .label(label)
        .a11y_selected(active)
        .px(8.0)
        .py(4.0)
        .gap(6.0)
        .items_center()
        .radius(radius::MD)
        .hover_group_pointer()
        .fill(fill)
        // Inside the edge, so no scrolling row clips it.
        .focus_ring(2.0, -2.0, fade(look.c.foreground, 0.55))
        .child(words)
}

/// One choice of a [`segmented`].
pub struct Segment {
    label: String,
    content: Option<El>,
}

impl Segment {
    /// A segment that draws its label.
    pub fn new(label: impl Into<String>) -> Segment {
        Segment {
            label: label.into(),
            content: None,
        }
    }

    /// One that draws `content` and says its label to a screen reader. A glyph is
    /// inked with the segment; anything with parts brings inks of its own.
    pub fn content(label: impl Into<String>, content: El) -> Segment {
        Segment {
            content: Some(content),
            ..Segment::new(label)
        }
    }
}

/// `Segmented.tsx`: equal segments on a pill, the thumb sliding between them.
/// `name` is the group's, for a screen reader; `at` is the pick, or `None`
/// where the value is no longer an option; `pick` wires each segment's press.
pub fn segmented(
    look: &Look,
    key: &str,
    name: &str,
    segments: Vec<Segment>,
    at: Option<usize>,
    pick: impl Fn(usize, El) -> El,
) -> El {
    let c = &look.c;
    let count = segments.len();
    // One layer under every label, so the thumb crosses beneath them.
    let thumb = shadows(el(), look.shadow("--shadow-button"))
        .key(format!("{key}/thumb"))
        .radius(PILL)
        .fill(c.thumb)
        .animated_changes()
        .instant_entrances()
        .matched(format!("{key}/thumb"))
        .matched_in_place()
        .matched_motion(Curve::tween(0.2, Easing::cubic(0.0, 0.0, 0.2, 1.0)));
    let track = |at: usize| {
        let cells = (0..count).map(|i| {
            el().grow(1.0)
                .h_full()
                .children((i == at).then(|| thumb.clone().w_full().h_full()))
        });
        row()
            .pin(Some(2.0), Some(2.0), Some(2.0), Some(2.0))
            .a11y_hidden()
            .children(cells)
    };
    let track = at.map(track);
    let segment = |(i, segment): (usize, Segment)| {
        let on = Some(i) == at;
        let content = segment
            .content
            .unwrap_or_else(|| text(segment.label.clone()).font(type_::UI));
        let content = fades(if on {
            content.color(c.foreground)
        } else {
            content.color(c.muted_foreground).group_color(c.foreground)
        });
        let cell = row()
            .key(format!("{key}/{i}"))
            .role("button")
            .label(segment.label)
            .checked(on)
            .min_w(0.0)
            .px(8.0)
            .py(4.0)
            .center()
            .radius(PILL)
            .hover_group_pointer()
            // The composer's `#` menu closes when its editor loses focus, which
            // a press here would do before the pick landed.
            .preserve_focus_on_press(true)
            .child(content);
        pick(i, outline(look, cell))
    };
    el().key(key)
        .role("group")
        .label(name)
        .equal_columns(count)
        .padding(2.0)
        .radius(PILL)
        .fill(c.well)
        .children(track)
        .children(segments.into_iter().enumerate().map(segment))
}

/// `IconToggle.tsx`: every option drawn as a glyph, the active one raised.
/// `pick` wires each one's press, and its tooltip where it wants one.
pub fn icon_toggle(
    look: &Look,
    key: &str,
    options: &[(&str, &'static Icon)],
    at: usize,
    pick: impl Fn(usize, El) -> El,
) -> El {
    let c = &look.c;
    let option = |(i, (label, glyph)): (usize, &(&str, &'static Icon))| {
        let on = i == at;
        // 1.5 where lucide draws 2.
        let glyph = icon(*glyph, 14.0).icon_stroke_scale(0.75);
        let cell = row()
            .key(format!("{key}/{i}"))
            .role("button")
            .label(*label)
            .checked(on)
            .padding(4.0)
            .radius(radius::SM)
            .hover_group_pointer();
        let cell = if on {
            shadows(cell.fill(c.thumb), look.shadow("--shadow-button")).child(glyph.color(c.foreground))
        } else {
            cell.child(fades(glyph.color(c.muted_foreground).group_color(c.foreground)))
        };
        pick(i, outline(look, cell))
    };
    row()
        .key(key)
        .gap(2.0)
        .padding(2.0)
        .items_center()
        .radius(radius::MD)
        .fill(c.well)
        .children(options.iter().enumerate().map(option))
}

/// [`segmented`] where every segment draws something and one is always picked.
pub fn pill_segmented(
    look: &Look,
    key: &str,
    name: &str,
    options: Vec<(String, El)>,
    at: usize,
    pick: impl Fn(usize, El) -> El,
) -> El {
    let segments = options
        .into_iter()
        .map(|(label, content)| Segment::content(label, content));
    segmented(look, key, name, segments.collect(), Some(at), pick)
}
