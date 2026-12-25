//! A split group as one tab: its members side by side, each its icon and title,
//! icons alone once a member's slot is too narrow for a word (`GroupTab`).
//!
//! The row draws the tab itself, its outline, press and drag, as it does any
//! other. ⌥-drag on a member moves it among the others, and its card with it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{Anim, Color, El, Transition, Tx, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Axis, Drags as Reordering, Reorder};
use ui_base::{App, prefetches, radius, type_};

use crate::Splits;
use crate::row::Tab;

/// A member's share of what one tab takes, with room for it all.
const BASIS: f32 = 176.0;
/// What a member keeps in a lit group, and in one that is not.
const LIT_MIN: f32 = 112.0;
const MIN: f32 = 28.0;
/// A member's words and cross go under this much room.
const WORDS: f32 = 64.0;

/// Each group's drag among its own members, and how wide they were drawn.
#[derive(Default)]
pub(crate) struct Drags {
    groups: RefCell<HashMap<String, Reorder>>,
    widths: HashMap<String, f32>,
    /// ⌥ is held, which is what makes a press on a member its own drag and not the row's.
    pub(crate) alt: bool,
}

/// Notes whether ⌥ is held. Answers whether that changed.
pub fn hold(app: &mut App, alt: bool) -> bool {
    let drags = &mut app.part_mut::<Splits>().tabs;
    std::mem::replace(&mut drags.alt, alt) != alt
}

/// The width a group of `n` asks for, and the least it takes.
pub fn widths(n: usize, lit: bool) -> [f32; 2] {
    let n = n as f32;
    [BASIS * n, if lit { LIT_MIN } else { MIN } * n]
}

/// What a group is called to a screen reader.
pub fn name(members: &[Tab]) -> String {
    let names: Vec<&str> = members.iter().map(|m| m.label.as_str()).collect();
    names.join(" and ")
}

/// How the row draws the tab they are in.
#[derive(Clone)]
pub struct Look {
    /// The tab's own key, which its hover group shares.
    pub tab: String,
    /// The words at rest, and with the pointer anywhere on the tab.
    pub rest: Color,
    pub hover: Color,
    /// A cross at rest.
    pub muted: Color,
}

type Close = fn(&mut App, &str, &mut Tx);

/// The members of `lead`'s group, filling the tab they are in.
pub fn members(app: &App, of: &str, lead: &str, members: Vec<Tab>, look: Look, close: Close) -> El {
    let line = row().w_full().h_full().grow(1.0).min_w(0.0).items_center();
    let Some(drags) = crate::of(app).map(|s| &s.tabs) else {
        return line;
    };
    let group = format!("{of}/{lead}");
    let mut groups = drags.groups.borrow_mut();
    let reorder = groups.entry(group.clone()).or_insert_with(|| Reorder::new(Axis::X));
    let list = format!("{}/members", look.tab);
    // Asked at the press alone, so letting ⌥ go first still drops it.
    let grips = (drags.alt || reorder.dragging().is_some()).then(|| {
        let (key, row, lead) = (group.clone(), of.to_string(), lead.to_string());
        Reordering::new(
            list.clone(),
            members.iter().map(|m| m.key.clone()),
            move |app: &mut App| {
                let groups = app.part_mut::<Splits>().tabs.groups.get_mut();
                groups.entry(key.clone()).or_insert_with(|| Reorder::new(Axis::X))
            },
            move |app: &mut App, _: &mut Tx, to| {
                app.part_mut::<Splits>().panes.move_in(&row, &lead, to.key, to.to);
                // Written already, with nothing to wait for.
                false
            },
        )
    });
    let line = reorder.list(line.key(list)).transition(Transition::none());
    let look = Rc::new(look);
    let held = reorder.dragging();
    line.children(members.into_iter().enumerate().map(|(i, m)| {
        let key = m.key.clone();
        let id = format!("{group}/{key}");
        let width = ui_base::laid_width(&id).or_else(|| drags.widths.get(&id).copied());
        let e = member(app, &group, m, &look, width, held == Some(i), close);
        let e = match &grips {
            Some(grips) => grips.grip(i, e),
            None => e,
        };
        reorder.item(i, &key, e)
    }))
}

fn member(app: &App, group: &str, m: Tab, look: &Look, width: Option<f32>, held: bool, close: Close) -> El {
    let theme = app.look();
    let end = if m.closes { 4.0 } else { 8.0 };
    let fits = move |w: Option<f32>| w.is_none_or(|w| w - 8.0 - end >= WORDS);
    let words = fits(width);
    // Lit with the whole tab, where the cross answers to this member alone.
    let label = words.then(|| {
        row()
            .hover_group_shared(look.tab.as_str())
            .hover_group_pointer()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .clip_fade_x_linear(0.0, 20.0)
            .child(
                text(m.label.clone())
                    .font(type_::UI)
                    .color(look.rest)
                    .group_color(look.hover)
                    .nowrap(),
            )
    });
    let cross = (words && m.closes).then(|| {
        let key = m.key.clone();
        row()
            .key(format!("{group}/{}/close", m.key))
            .role("button")
            .label(format!("Close {}", m.label))
            .shrink_by(0.0)
            .padding(2.0)
            .radius(radius::SM)
            .cursor(rune::Cursor::Pointer)
            .group_opacity(0.0, 1.0)
            .group_motion(Anim::INSTANT, Anim::INSTANT)
            .hover_group_pointer()
            .preserve_focus_on_press(true)
            .child(icon(&lucide::X, 12.0).color(look.muted).group_color(theme.c.foreground))
            .on_press(move |app: &mut App, tx: &mut Tx| close(app, &key, tx))
    });
    let mut e = row()
        .key(format!("{group}/{}", m.key))
        .hover_group_pointer()
        .h_full()
        .flex_basis(0.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .pl(8.0)
        .pr(end)
        .radius(radius::MD)
        .transition(Transition::none());
    if !words {
        e = e.justify_center();
    }
    if held {
        e = e.fill(theme.c.thumb).outline(1.0, 0.0, theme.c.hairline).paint_order(1);
    }
    let sized = format!("{group}/{}", m.key);
    e = e.child(m.icon).children(label).children(cross).on_layout_tx(
        move |app: &mut App, [_, _, w, _]: [f32; 4], tx: &mut Tx| {
            let widths = &mut app.part_mut::<Splits>().tabs.widths;
            let was = widths.insert(sized.clone(), w);
            // Only a width crossing the one step redraws it.
            if fits(was) == fits(Some(w)) {
                tx.live_only();
            }
        },
    );
    match m.prefetch {
        Some(task) => prefetches(e, &task, false),
        None => e,
    }
}
