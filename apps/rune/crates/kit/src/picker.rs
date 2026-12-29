//! `composer/PickerMenu.tsx`: the list that opens over the composer while `/`,
//! `@` or `#` is being typed.
//!
//! It never takes focus: the editor keeps it, so typing goes on filtering, and
//! the composer turns its own arrow keys into `active` with [`step`].

use std::cell::Cell;
use std::rc::Rc;

use rune::{Align, Color, Cursor, El, LoopSpec, ScrollSpec, Side, Spring, Tx, col, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::{Layer, Look, SHADOW_MD, kbd, shadows};

const ROW: f32 = 32.0;
/// Seven rows, then it scrolls. The framed list adds its own 4px at each end.
const BARE_MAX: f32 = 7.0 * ROW;
const INSET: f32 = 4.0;
/// `backdrop-blur-lg`: less than a menu's, since `picker` is the heavier wash.
const BLUR: f32 = 16.0;
/// Between the list, its hint row and the card it opens off.
const GAP: f32 = 6.0;

thread_local! {
    /// Where the pointer last really was. Scrolling the list slides another row
    /// under a still pointer, and taking that for a hover snapped the highlight
    /// back while the reader was arrowing past the last visible row.
    static POINTER: Cell<Option<[f32; 2]>> = const { Cell::new(None) };
}

/// One row: what it is, and what it says. The row itself, its height, inset and
/// highlight, is the picker's.
pub struct PickerRow {
    pub key: String,
    pub content: Vec<El>,
}

/// Rows under one heading, set only where the grouping isn't plain from them.
#[derive(Default)]
pub struct PickerGroup {
    pub label: Option<String>,
    pub rows: Vec<PickerRow>,
}

/// The row an arrow key lands on: round the ends, since there is nowhere else
/// to go from either.
pub fn step(active: usize, rows: usize, delta: isize) -> usize {
    match rows {
        0 => 0,
        _ => (active as isize + delta).rem_euclid(rows as isize) as usize,
    }
}

type Pick<S> = Rc<dyn Fn(&mut S, usize, bool, &mut Tx)>;
type Hover<S> = Rc<dyn Fn(&mut S, usize, &mut Tx)>;

/// The list, its frame and the hint row beside it.
pub struct Picker<S: 'static> {
    key: String,
    label: String,
    groups: Vec<PickerGroup>,
    active: usize,
    bare: bool,
    loading: bool,
    note: Option<String>,
    header: Option<El>,
    keep_open_hint: bool,
    extra_hint: Option<El>,
    on_pick: Option<Pick<S>>,
    on_hover: Option<Hover<S>>,
}

impl<S: 'static> Picker<S> {
    /// `active` counts through every group's rows as one list. `label` names it
    /// for assistive tech.
    pub fn new(key: impl Into<String>, label: impl Into<String>, groups: Vec<PickerGroup>, active: usize) -> Self {
        Picker {
            key: key.into(),
            label: label.into(),
            groups,
            active,
            bare: false,
            loading: false,
            note: None,
            header: None,
            keep_open_hint: false,
            extra_hint: None,
            on_pick: None,
            on_hover: None,
        }
    }

    /// The new-task composer's: no frame or fill of its own, and opened below.
    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }

    /// Draws placeholder rows, where there are no rows yet.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// One line where there are no rows and none are coming.
    pub fn empty_note(mut self, note: Option<String>) -> Self {
        self.note = note;
        self
    }

    /// A row above the list that stays put as it scrolls. Whatever it holds must
    /// leave focus in the editor.
    pub fn header(mut self, header: Option<El>) -> Self {
        self.header = header;
        self
    }

    /// Names ⌘⏎ in the hint row, for the picker that stays open on it.
    pub fn keep_open_hint(mut self, on: bool) -> Self {
        self.keep_open_hint = on;
        self
    }

    /// One more key in the hint row, after the rest.
    pub fn extra_hint(mut self, hint: Option<El>) -> Self {
        self.extra_hint = hint;
        self
    }

    /// A row was clicked, and whether ⌘ (Ctrl elsewhere) was held to keep the
    /// list open.
    pub fn on_pick(mut self, act: impl Fn(&mut S, usize, bool, &mut Tx) + 'static) -> Self {
        self.on_pick = Some(Rc::new(act));
        self
    }

    /// The pointer moved onto a row, which moves the one selection there.
    pub fn on_hover(mut self, act: impl Fn(&mut S, usize, &mut Tx) + 'static) -> Self {
        self.on_hover = Some(Rc::new(act));
        self
    }

    fn rows(&self) -> usize {
        self.groups.iter().map(|g| g.rows.len()).sum()
    }

    /// Opens it off the composer card keyed `card`, as wide as the card: over it,
    /// or under it when bare. Nothing where there are no rows and nothing to say.
    pub fn build(self, look: &Look, layer: &mut Layer, card: &str) {
        let (key, bare) = (self.key.clone(), self.bare);
        let Some(list) = self.view(look) else { return };
        let width = rune::memo::layout_with(card, |r| r[2]).unwrap_or(0.0);
        let (side, gap) = match bare {
            // The card's own padding is the gap here, and with no edge on either
            // the two would read as drifted apart.
            true => (Side::Bottom, -GAP),
            false => (Side::Top, GAP),
        };
        layer.push(
            list.key(key)
                .w(width)
                .anchored(card, side, Align::Start, gap)
                .anchored_flip(false)
                .anchored_shift(false),
        );
    }

    /// The list alone, as wide as whatever holds it.
    pub fn view(mut self, look: &Look) -> Option<El> {
        let rows = self.rows();
        if rows == 0 && !self.loading && self.note.is_none() {
            return None;
        }
        let bare = self.bare;
        let hint = (rows > 0).then(|| self.hint(look));
        let header = self.header.take();
        let frame = col()
            .w_full()
            .children(header.map(|h| match bare {
                true => col().pb(INSET).child(h),
                false => col().padding(INSET).pb(0.0).child(h),
            }))
            .child(self.list(look, rows));
        let frame = match bare {
            true => frame,
            false => {
                let fill = look.c.picker;
                let frame = shadows(frame.fill(fill), SHADOW_MD)
                    .radius(radius::XL)
                    .border(1.0, look.c.hairline_strong)
                    .border_layout()
                    .clip_rounded(radius::XL);
                match fill.a < 1.0 {
                    true => frame.backdrop_blur(BLUR),
                    false => frame,
                }
            }
        };
        let (above, below) = if bare { (None, hint) } else { (hint, None) };
        Some(
            col()
                .gap(GAP)
                .preserve_focus_on_press(true)
                .on_mount_any(|tx| {
                    POINTER.set(None);
                    tx.live_only();
                })
                .children(above)
                .child(frame)
                .children(below),
        )
    }

    fn list(self, look: &Look, rows: usize) -> El {
        let (c, key) = (&look.c, format!("{}/list", self.key));
        let mut list = col()
            .key(key.clone())
            .w_full()
            // The highlight is on one row or another, never between two.
            .motion(Spring::NONE)
            .scroll(ScrollSpec::default())
            .scroll_margin(if self.bare { 0.0 } else { INSET })
            .max_h(if self.bare { BARE_MAX } else { BARE_MAX + 2.0 * INSET })
            .padding(if self.bare { 0.0 } else { INSET });
        // A box holding one sentence is not a listbox: called one, a screen
        // reader announces an empty list where the sentence is the answer.
        list = match rows > 0 || self.loading {
            true => list.role("listbox").label(self.label.clone()).busy(self.loading),
            false => list.role("status"),
        };
        if rows == 0 {
            return match (self.loading, self.note) {
                (false, Some(note)) => list.child(
                    row()
                        .h(ROW)
                        .px(8.0)
                        .items_center()
                        .child(text(note).font(type_::UI).color(c.muted_foreground)),
                ),
                _ => list.child(skeleton(look)),
            };
        }

        let mut index = 0;
        let mut active_key = None;
        let mut after_label = false;
        for (g, group) in self.groups.into_iter().enumerate() {
            let mut section = col().key(group.label.clone().unwrap_or_else(|| format!("group-{g}")));
            if g > 0 {
                section = section.mt(8.0);
                if after_label {
                    section = section.child(dotted(fade(c.border, 0.4)).mb(8.0));
                }
            }
            after_label = group.label.is_some();
            section = section.children(group.label.map(|label| {
                row()
                    .px(8.0)
                    .pb(2.0)
                    .child(text(label).font(type_::UI).color(fade(c.muted_foreground, 0.5)))
            }));
            for item in group.rows {
                let i = index;
                index += 1;
                let active = i == self.active;
                let row_key = format!("{key}/{}", item.key);
                if active {
                    active_key = Some(row_key.clone());
                }
                let fill = match (active, self.bare) {
                    (false, _) => Color::TRANSPARENT,
                    // A flat fill is a slab laid straight on the page.
                    (true, true) => c.veil_strong,
                    (true, false) => look.var("--accent"),
                };
                let mut e = row()
                    .key(row_key)
                    .role("option")
                    .checked(active)
                    .h(ROW)
                    .w_full()
                    .px(8.0)
                    .gap(8.0)
                    .items_center()
                    .radius(radius::LG)
                    .fill(fill)
                    .cursor(Cursor::Pointer)
                    .focusable(false)
                    .children(item.content);
                if let Some(pick) = self.on_pick.clone() {
                    e = e.on_press(move |s: &mut S, tx: &mut Tx| {
                        let mods = tx.mods();
                        pick(s, i, mods.cmd || mods.ctrl, tx);
                    });
                }
                if let Some(hover) = self.on_hover.clone() {
                    e = e.on_pointer_move_local(move |s: &mut S, p, tx: &mut Tx| {
                        let at = [p.window_x, p.window_y];
                        if POINTER.replace(Some(at)) == Some(at) || active {
                            return tx.live_only();
                        }
                        hover(s, i, tx);
                    });
                }
                section = section.child(e);
            }
            list = list.child(section);
        }
        // Mounts anew as the selection moves and only then, so a wheel or a new
        // query scrolls nothing back. `scroll_into_view_in` moves this list alone,
        // never the transcript behind it.
        list.children(active_key.map(|row| {
            el().key(format!("{key}/at-{}", self.active))
                .absolute(0.0, 0.0)
                .on_mount_any(move |tx| {
                    tx.instant();
                    tx.scroll_into_view_in(key.clone(), row.clone());
                })
        }))
    }

    /// Outside the frame: nothing about a list that never holds focus says it
    /// is walked with the keys.
    fn hint(&mut self, look: &Look) -> El {
        let c = &look.c;
        let says = |word: &'static str| {
            // Mono, as Tailwind's reset leaves the words inside a `<kbd>`.
            text(word)
                .font(type_::UI.mono())
                .color(fade(c.muted_foreground, 0.5))
                .ml(2.0)
        };
        let keys = |caps: Vec<El>, word| row().items_center().gap(4.0).children(caps).child(says(word));
        let modifier = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
        row()
            .items_center()
            .gap(12.0)
            .px(6.0)
            .py(4.0)
            .radius(radius::LG)
            // The page's own colour, so what is scrolled behind doesn't show
            // through the words.
            .fill(if self.bare { Color::TRANSPARENT } else { c.background })
            .child(keys(vec![kbd(look, "↑"), kbd(look, "↓")], "navigate"))
            .child(keys(vec![enter(look)], "select"))
            .children(
                self.keep_open_hint
                    .then(|| keys(vec![kbd(look, modifier), enter(look)], "add another")),
            )
            .children(self.extra_hint.take())
    }
}

/// The Return cap, whose mark is an icon.
fn enter(look: &Look) -> El {
    row()
        .h(20.0)
        .min_w(20.0)
        .px(4.0)
        .center()
        .radius(radius::SM)
        .fill(look.c.muted)
        .child(icon(&lucide::CORNER_DOWN_LEFT, 12.0).color(look.c.muted_foreground))
}

/// A 1px dotted rule. Only a whole border can be dashed, so this is the top edge
/// of one, the rest cut off.
pub fn dotted(color: Color) -> El {
    el().h(1.0).w_full().clip_rounded(0.0).child(
        // Half a point out, where React's dots start.
        el().pin(Some(-2.5), Some(0.0), Some(-2.5), None)
            .h(8.0)
            .border(1.0, color)
            .border_dash(1.0, 1.0),
    )
}

/// Three rows of uneven width, shaped like the issue rows that replace them.
fn skeleton(look: &Look) -> El {
    let ink = look.c.muted_foreground;
    let bar = |w: f32, share: f32| {
        el().size(w, 12.0)
            .radius(4.0)
            .fill(fade(ink, share))
            .looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0).essential(true))
    };
    col().a11y_hidden().children([176.0, 112.0, 144.0].map(|w| {
        row()
            .h(ROW)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .child(bar(14.0, 0.2).h(14.0).radius(7.0))
            .child(bar(56.0, 0.2))
            .child(bar(w, 0.1))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_go_round_the_ends() {
        assert_eq!(step(0, 3, -1), 2);
        assert_eq!(step(2, 3, 1), 0);
        assert_eq!(step(1, 3, 1), 2);
        assert_eq!(step(0, 0, 1), 0);
    }

    fn listed(groups: Vec<PickerGroup>) -> Picker<()> {
        Picker::new("p", "Commands", groups, 0)
    }

    #[test]
    fn draws_nothing_with_no_rows_and_nothing_to_say() {
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        assert!(listed(Vec::new()).view(&look).is_none());
        assert!(listed(vec![PickerGroup::default()]).view(&look).is_none());
        assert!(listed(Vec::new()).loading(true).view(&look).is_some());
        assert!(listed(Vec::new()).empty_note(Some("None".into())).view(&look).is_some());
    }
}
