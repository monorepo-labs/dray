//! One tab of the strip (`ItemTab` and App.css's `.tab-strip`).

use std::f32::consts::{FRAC_PI_2, PI};

use rune::color::srgb_encode;
use rune::{Anim, Color, Curve, Easing, El, LineCap, Path, Shape, Side, Transition, Tx, canvas, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::shadows;
use ui_base::theme::{Theme, over};
use ui_base::{App, fade, radius, type_};

use crate::acts;
use crate::order::Key;
use crate::rename::{self, renaming};
use crate::row::{Icon, Item, Rows, rows};

/// A tab's height: it runs down to the strip's floor.
pub const HEIGHT: f32 = 34.0;
/// `--tab-r`: the lit tab's top corners and the flares at its feet.
const CURVE: f32 = 10.0;
/// What a tab takes when there is room, and what the lit one keeps.
const BASIS: f32 = 176.0;

/// `duration-150 ease-out`.
pub fn ease() -> Curve {
    Curve::tween(0.15, Easing::cubic(0.0, 0.0, 0.2, 1.0))
}

/// A pointer or a key on a tab.
pub type Act = fn(&mut App, &str, &mut Tx);

/// What the strip does with its tabs; the new-task page's row does less.
#[derive(Clone, Copy)]
pub struct Wiring {
    pub pick: Act,
    pub close: Act,
    /// Tabs here can be dragged along the row, duplicated and renamed.
    pub arranged: bool,
}

/// How a tab sits in its row while something moves.
#[derive(Clone, Copy, Default)]
pub struct Pose {
    /// Under the pointer.
    pub held: bool,
    /// How much of its left foot shows, `0.0` where it runs into the sheet's own edge.
    pub foot: f32,
}

/// The inks a tab is drawn in, which a page's own colour changes (`tint`).
struct Ink {
    fill: Color,
    text: Color,
    muted: Color,
}

fn ink(look: &Theme, fill: Option<Color>) -> Ink {
    let Some(fill) = fill else {
        return Ink {
            fill: look.sheet(),
            text: look.c.foreground,
            muted: look.c.muted_foreground,
        };
    };
    let byte = |c: f32| srgb_encode(c) * 255.0;
    let light = 0.2126 * byte(fill.r) + 0.7152 * byte(fill.g) + 0.0722 * byte(fill.b);
    let (ink, quiet) = if light < 140.0 {
        (Color::WHITE, 0.6)
    } else {
        (Color::BLACK, 0.55)
    };
    Ink {
        fill,
        text: ink,
        muted: fade(ink, quiet),
    }
}

/// The hairline round a lit tab.
struct Edge {
    top: Color,
    side: Color,
    foot: Color,
    /// The sheet's own sides carried up the tab, as two half-pixel columns.
    columns: Option<[Color; 2]>,
}

fn edge(look: &Theme) -> Edge {
    // On the tab itself: one palette sets these there, to match the sheet's drops.
    let strip = look.element("tab-strip", &[]);
    let ink = |name| strip.color(name).unwrap_or(Color::TRANSPARENT);
    let columns = strip.color("--tab-side-out").zip(strip.color("--tab-side-in"));
    // Laid on the frame there rather than the tab's fill, as `--tab-under` says.
    let laid = |c: Color| if columns.is_some() { over(c, look.frame()) } else { c };
    Edge {
        top: laid(ink("--tab-edge-top")),
        side: laid(ink("--tab-edge-side")),
        foot: ink("--tab-edge-foot"),
        columns: columns.map(|(out, inner)| [out, inner]),
    }
}

/// Behind a lit tab's label: the fill, the hairline round it, and its feet.
fn lit_shape(look: &Theme, edge: &Edge, fill: Color, foot: f32) -> Vec<El> {
    // A point taller than the tab, so the edge's own foot falls past the strip's
    // floor, which has none.
    let at = |share: f32| share * HEIGHT / (HEIGHT + 1.0);
    let body = el()
        .absolute(0.0, 0.0)
        .w_full()
        .h(HEIGHT + 1.0)
        .corners([CURVE, CURVE, 0.0, 0.0])
        .fill(fill)
        .border_linear_gradient(
            1.0,
            PI,
            [
                (0.0, edge.top),
                (at(0.45), edge.side),
                (at(0.72), edge.foot),
                (1.0, edge.foot),
            ],
        );
    let mut shape = vec![shadows(body, look.shadow("--tab-drops"))];
    if let Some([out, inner]) = edge.columns {
        let column = |left, right, c| el().pin(left, Some(CURVE), right, Some(0.0)).w(0.5).fill(c);
        shape.extend([
            column(Some(0.0), None, out),
            column(Some(0.5), None, inner),
            column(None, Some(0.5), inner),
            column(None, Some(0.0), out),
        ]);
    }
    if foot > 0.0 {
        let size = foot * CURVE;
        shape.push(flare(fill, edge.foot, size, false).pin(Some(1.0 - size), None, None, Some(0.0)));
    }
    shape.push(flare(fill, edge.foot, CURVE, true).pin(None, None, Some(1.0 - CURVE), Some(0.0)));
    shape
}

/// A foot: the tab's fill outside a quarter circle of the frame, edged in the
/// hairline. Its square overlaps the tab's border by that border's own column.
fn flare(fill: Color, edge: Color, size: f32, right: bool) -> El {
    let cx = if right { size } else { 0.0 };
    let turn = if right { (FRAC_PI_2, PI) } else { (0.0, FRAC_PI_2) };
    let arc = |r: f32| Path::arc([cx, 0.0], r, turn.0, turn.1);
    // The gradient hands the frame over to the fill in the last half point.
    let r = size - 0.25;
    let side = if right { -1.0 } else { 1.0 };
    let k = 0.552_284_8;
    let corner = Path::new()
        .move_to([cx + side * r, 0.0])
        .cubic_to([cx + side * r, r * k], [cx + side * r * k, r], [cx, r])
        .line_to([cx, size])
        .line_to([cx + side * size, size])
        .line_to([cx + side * size, 0.0])
        .close();
    let shape = Shape::new()
        .fill_path(&corner, fill)
        .stroke_path(&arc(size - 0.75), 0.75, LineCap::Butt, edge)
        .view_box(size, size);
    canvas(shape).size(size, size)
}

/// Comes and goes at once, as an element does in a page.
pub fn still(e: El) -> El {
    e.transition(Transition::none())
}

/// A stop for Tab, in the ring the browser draws round one (`outline-ring/50`).
pub fn reached(look: &Theme, e: El) -> El {
    e.focusable(true).focus_ring(2.0, -1.0, fade(look.c.ring, 0.5))
}

/// Where a tab's own width leaves no room for a part of it. A container query
/// reads the content box, 14px in from the tab's edges.
fn fits(width: Option<f32>, past: f32) -> bool {
    width.is_none_or(|w| w - 14.0 > past)
}

/// A tab of `row`, drawn as `item` says.
pub fn tab(app: &App, row_id: &str, item: Item, wiring: Wiring, pose: Pose) -> El {
    let look = app.look();
    let key = item.key.clone();
    let id = format!("tab/{row_id}/{key}");
    let ink = ink(look, item.fill.filter(|_| item.active));
    // Only a tab the row sizes answers to its own width.
    let width = rows(app)
        .widths
        .get(&key)
        .copied()
        .filter(|_| item.closes && !item.fixed);
    let rest = if item.active { ink.text } else { look.c.muted_foreground };

    let members = item.group.clone();
    let grouped = members.is_some();
    let label = match renaming(app, row_id).filter(|_| item.renames && item.active) {
        Some(field) => Some(field),
        None => fits(width, 40.0).then(|| {
            let words = text(item.label.clone())
                .font(type_::UI)
                .color(rest)
                .group_color(ink.text)
                .nowrap();
            if item.fixed {
                words
            } else {
                still(row())
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .clip_fade_x_linear(0.0, 20.0)
                    .child(words)
            }
        }),
    };
    let machine = item.machine.as_ref().filter(|_| fits(width, 100.0)).map(|name| {
        still(row())
            .label(format!("Runs on {name}"))
            .help(format!("Runs on {name}"))
            .help_side(Side::Bottom)
            .child(icon(&lucide::SERVER, 12.0).color(ink.muted))
    });
    let cross = (item.closes && !item.locked && fits(width, 100.0)).then(|| {
        let (close, key, id) = (wiring.close, key.clone(), format!("{id}/close"));
        reached(look, still(row()))
            .key(id.clone())
            .label(format!("Close {}", item.label))
            .padding(2.0)
            .radius(radius::SM)
            .group_opacity(0.0, 1.0)
            // `transition-colors` leaves opacity out.
            .group_motion(Anim::INSTANT, Anim::INSTANT)
            .group_focus_within(id)
            .hover_group_pointer()
            .child(icon(&lucide::X, 12.0).color(ink.muted).group_color(ink.text))
            .on_press(move |app: &mut App, tx: &mut Tx| close(app, &key, tx))
    });

    let mark = match item.icon {
        Icon::Mark(mark) => mark.el(app, ink.muted),
        Icon::Theirs(el) => el,
    };
    let mut e = still(row())
        .key(id.clone())
        .role("tab")
        .label(
            members
                .as_ref()
                .map_or_else(|| item.label.clone(), |m| ui_splits::tab::name(m)),
        )
        .a11y_selected(item.active)
        .h(HEIGHT)
        .self_end()
        .items_center()
        .gap(6.0)
        // The border is drawn inside the box here, so it is one more point of each.
        .pl(9.0)
        .pr(if item.closes { 5.0 } else { 9.0 })
        .pt(1.0)
        .pb(3.0)
        .hover_group_pointer()
        .hover_motion(ease(), ease())
        .frame_motion(ease())
        .paint_order(i16::from(item.active) * 10);
    if !item.fixed {
        e = e
            .flex_basis(BASIS)
            .shrink()
            .min_w(if item.active { BASIS } else { 24.0 });
    }
    if let Some(members) = &members {
        let [basis, least] = ui_splits::tab::widths(members.len(), item.active);
        e = e
            .flex_basis(basis)
            .shrink()
            .min_w(least)
            .gap(0.0)
            .pl(1.0)
            .pr(1.0)
            .hover_group_shared(id.clone());
    }
    e = if item.active {
        let edge = edge(look);
        let shape = lit_shape(look, &edge, ink.fill, pose.foot);
        // For its focus ring alone: the shape draws its own.
        let e = e
            .corners([CURVE, CURVE, 0.0, 0.0])
            .children(shape.into_iter().map(|s| still(s).inert()));
        // `--tab-shadow`, which only that palette casts.
        match edge.columns {
            Some(_) => e.drop_shadow(0.0, 0.0, 3.0, fade(Color::BLACK, 0.1)),
            None => e,
        }
    } else {
        // 28px, the strip's other hover pills, on its centre line with the label.
        let pill = fade(look.var("--sidebar-accent"), 0.5);
        e.child(
            still(el())
                .pin(Some(2.0), Some(2.0), Some(2.0), Some(4.0))
                .radius(CURVE - 2.0)
                .fill(if pose.held { pill } else { Color::TRANSPARENT })
                .group_fill(pill)
                // A group keeps the outline that says its members travel together.
                .border(if grouped { 1.0 } else { 0.0 }, look.c.hairline_strong)
                .inert(),
        )
    };
    let over = item
        .overlay
        .map(|o| still(el()).absolute(0.0, 0.0).w_full().h_full().inert().child(o));
    if let Some(members) = members {
        let look = ui_splits::tab::Look {
            tab: id,
            rest,
            hover: ink.text,
            muted: ink.muted,
        };
        let close = |app: &mut App, key: &str, tx: &mut Tx| {
            acts::close_member(app, key, tx);
        };
        let e = e.child(ui_splits::tab::members(app, row_id, &key, members, look, close));
        return wire(reached(app.look(), e), row_id, key, item.active, wiring);
    }
    let e = e
        .children(over)
        .child(mark)
        .children(label)
        .children(machine)
        .children(cross);
    wire(reached(look, e), row_id, key, item.active, wiring)
}

/// The presses and keys of a tab.
fn wire(e: El, row_id: &str, key: Key, active: bool, wiring: Wiring) -> El {
    let on = |act: Act| {
        let key = key.clone();
        move |app: &mut App, tx: &mut Tx| act(app, &key, tx)
    };
    let sized = key.clone();
    let mut e = e
        .on_press(on(wiring.pick))
        // A press begun on one tab and released on another closes neither.
        .on_middle_press(on(wiring.close))
        .on_layout_tx(move |app: &mut App, [_, _, w, _]: [f32; 4], tx: &mut Tx| {
            let rows = app.part_mut::<Rows>();
            let was = rows.widths.insert(sized.clone(), w);
            // Only a width crossing one of the tab's own steps redraws it.
            let steps = |w| (fits(w, 40.0), fits(w, 100.0));
            if steps(was) == steps(Some(w)) {
                tx.live_only();
            }
        });
    if !wiring.arranged {
        return e;
    }
    let (menu, hovered) = (key.clone(), key.clone());
    let row = row_id.to_string();
    e = e
        .on_secondary_press(move |app: &mut App, p: rune::PointerPress, _: &mut Tx| {
            acts::open_tab_menu(app, &menu, (p.x, p.y))
        })
        .on_hover_change(move |app: &mut App, on: bool, tx: &mut Tx| acts::hover(app, &hovered, on, tx));
    let cross = format!("tab/{row_id}/{key}/close");
    e.on_key(move |app: &mut App, k: &rune::KeyEvent, tx: &mut Tx| {
        let enter = k.key == rune::Key::Enter;
        // Not a key meant for the cross inside, nor for the field.
        if !(enter || k.key == rune::Key::Text(" ".into())) || tx.focus_within(&cross) || rename::open(app) {
            return false;
        }
        if !(enter && active && key == "chat" && rename::start(app, &row, tx)) {
            acts::press_key(app, &key, tx);
        }
        true
    })
    // A press here is a drag's first, which takes no focus: the title being
    // edited closes as its tab goes unlit, not on a blur.
    .preserve_focus_on_press(true)
}
